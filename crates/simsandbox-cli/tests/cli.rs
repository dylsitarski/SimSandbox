//! The headless interface as an agent uses it (ADR 0039): every command
//! through the built binary, its JSON parsed back.

use serde_json::Value;
use std::path::PathBuf;
use std::process::{Command, Output};

fn simsandbox(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_simsandbox"))
        .args(args)
        .output()
        .expect("the binary runs")
}

fn example(name: &str) -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    root.join(name).to_string_lossy().into_owned()
}

fn json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "{e}: {}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

/// A scratch file in the target directory, unique to the test.
fn scratch(name: &str, text: &str) -> String {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

#[test]
fn describe_lists_every_type_and_describes_one() {
    let out = simsandbox(&["describe"]);
    assert!(out.status.success());
    let all = json(&out);
    let names: Vec<&str> = all["block_types"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["type"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"eq.equations") && names.contains(&"agents.grazers"));
    assert!(all["view_types"].as_array().unwrap().len() >= 8);

    let one = json(&simsandbox(&["describe", "eq.lorenz"]));
    assert_eq!(one["interface"]["ports"][0]["name"], "xyz");
    let view = json(&simsandbox(&["describe", "plot.heatmap"]));
    assert_eq!(view["type"], "plot.heatmap");
    let unknown = simsandbox(&["describe", "eq.nothing"]);
    assert!(!unknown.status.success());
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("known: "));
}

#[test]
fn schema_is_json() {
    let schema = json(&simsandbox(&["schema"]));
    assert!(schema["properties"]["blocks"].is_object());
}

#[test]
fn check_reports_problems_with_where_they_are_and_fails() {
    let ok = simsandbox(&["check", &example("grazing.ssbx.json")]);
    assert!(ok.status.success());
    let report = json(&ok);
    assert_eq!(report["ok"], true);
    assert!(report["recorded"]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f == "sheep.position"));

    let bad = scratch(
        "bad-method.json",
        r#"{"format": 1, "blocks": [{"name": "a", "type": "eq.lorenz", "method": {"name": "leapfrog"}}]}"#,
    );
    let out = simsandbox(&["check", &bad]);
    assert!(!out.status.success());
    let report = json(&out);
    assert_eq!(report["ok"], false);
    assert_eq!(report["errors"][0]["path"], "blocks[0].method");
}

#[test]
fn run_writes_csv_or_json_with_populations() {
    let csv = simsandbox(&["run", &example("lorenz.ssbx.json"), "--t-end", "0.1"]);
    assert!(csv.status.success());
    let text = String::from_utf8(csv.stdout).unwrap();
    assert_eq!(text.lines().count(), 1 + 11);

    let out = simsandbox(&[
        "run",
        &example("grazing.ssbx.json"),
        "--t-end",
        "1",
        "--format",
        "json",
    ]);
    let run = json(&out);
    let rows = run["rows"].as_u64().unwrap() as usize;
    assert_eq!(run["index"]["t"].as_array().unwrap().len(), rows);
    let grass = &run["outputs"]["grass.grass"];
    assert_eq!(grass["shape"]["nx"], 40);
    assert_eq!(grass["values"][0].as_array().unwrap().len(), 1600);
    let count = &run["outputs"]["sheep.count"]["values"];
    let positions = &run["populations"]["sheep.position"];
    assert_eq!(positions["dim"], 2);
    for k in 0..rows {
        let n = positions["frames"][k].as_array().unwrap().len();
        assert_eq!(n as f64, count[k].as_f64().unwrap());
    }

    // A model whose only runs are its study's: one row per run (ADR 0071).
    let studied = json(&simsandbox(&[
        "run",
        &example("resonance.ssbx.json"),
        "--format",
        "json",
    ]));
    assert!(studied["outputs"]["curve.w"]["values"].is_array());
    assert_eq!(
        studied["index"]["run"].as_array().unwrap().len(),
        studied["rows"].as_u64().unwrap() as usize
    );
}

#[test]
fn render_writes_a_png_of_the_views() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let png = dir.join("pendulum.png");
    let _ = std::fs::remove_file(&png);
    let out = simsandbox(&[
        "render",
        &example("pendulum.ssbx.json"),
        "--t-end",
        "2",
        "--out",
        &png.to_string_lossy(),
        "--width",
        "320",
        "--height",
        "200",
        "--scale",
        "2",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let bytes = std::fs::read(&png).unwrap();
    assert_eq!(&bytes[1..4], b"PNG");
    // The IHDR chunk: width and height, big-endian, in pixels.
    let size = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    assert_eq!((size(16), size(20)), (640, 400));

    let missing = simsandbox(&["render", &example("pendulum.ssbx.json")]);
    assert!(String::from_utf8_lossy(&missing.stderr).contains("--out"));
}

#[test]
fn the_diagram_renders_and_start_from_writes_a_file_that_starts_there() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let png = dir.join("cruise-diagram.png");
    let out = simsandbox(&[
        "render",
        &example("cruise-control.ssbx.json"),
        "--diagram",
        "--out",
        &png.to_string_lossy(),
        "--width",
        "400",
        "--height",
        "300",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(&std::fs::read(&png).unwrap()[1..4], b"PNG");

    let started = dir.join("cruise-at-30.json");
    let out = simsandbox(&[
        "start-from",
        &example("cruise-control.ssbx.json"),
        "--t",
        "30",
        "--out",
        &started.to_string_lossy(),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("v0 = "));
    let first = json(&simsandbox(&[
        "run",
        &started.to_string_lossy(),
        "--t-end",
        "0.1",
        "--format",
        "json",
    ]));
    let before = json(&simsandbox(&[
        "run",
        &example("cruise-control.ssbx.json"),
        "--t-end",
        "30",
        "--format",
        "json",
    ]));
    let v = |r: &Value, k: usize| r["outputs"]["car.v"]["values"][k].as_f64().unwrap();
    let last = before["rows"].as_u64().unwrap() as usize - 1;
    assert_eq!(v(&first, 0), v(&before, last));
}

#[test]
fn upgrade_writes_the_current_form_of_an_older_file() {
    let old = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../simsandbox-file/tests/old/adr-0014-single-view.json");
    let out = simsandbox(&["upgrade", &old.to_string_lossy()]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("converted: controls.view"));
    let current = std::fs::read_to_string(old.with_extension("current.json")).unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), current);
    let report = json(&simsandbox(&["check", &old.to_string_lossy()]));
    assert!(!report["conversions"].as_array().unwrap().is_empty());
}

/// Standard error's lines, each one JSON object (`--errors json`).
fn json_lines(out: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&out.stderr)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
        .collect()
}

#[test]
fn help_goes_to_standard_output_and_succeeds() {
    for flag in ["--help", "-h", "help"] {
        let out = simsandbox(&[flag]);
        assert_eq!(out.status.code(), Some(0), "{flag}");
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.starts_with("usage: simsandbox"), "{flag}: {text}");
        assert!(text.contains("start-from FILE") && text.contains("Exit status"));
        assert!(out.stderr.is_empty());
    }
    // Each command's own help, two ways.
    for args in [
        &["run", "--help"][..],
        &["help", "run"],
        &["run", "FILE", "-h"],
    ] {
        let out = simsandbox(args);
        assert_eq!(out.status.code(), Some(0), "{args:?}");
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.starts_with("usage: simsandbox run FILE"), "{text}");
        assert!(text.contains("--save-probes DIR"));
    }
    for command in [
        "check",
        "describe",
        "schema",
        "render",
        "start-from",
        "upgrade",
    ] {
        let out = simsandbox(&[command, "--help"]);
        assert_eq!(out.status.code(), Some(0), "{command}");
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(
            text.starts_with(&format!("usage: simsandbox {command}")),
            "{text}"
        );
    }
    // No arguments: the usage on standard error, as a usage error.
    let none = simsandbox(&[]);
    assert_eq!(none.status.code(), Some(2));
    assert!(none.stdout.is_empty());
    assert!(String::from_utf8_lossy(&none.stderr).starts_with("usage: simsandbox"));
    // The leftover `lorenz` command is gone.
    assert_eq!(simsandbox(&["lorenz"]).status.code(), Some(2));
}

#[test]
fn exit_status_says_how_a_command_failed() {
    // 2: usage errors.
    let usage = [
        &["frobnicate"][..],
        &["run"],
        &["run", &example("lorenz.ssbx.json"), "--bogus", "1"],
        &["run", &example("lorenz.ssbx.json"), "--t-end", "-1"],
        &["run", &example("lorenz.ssbx.json"), "--format", "xml"],
        &["run", &example("lorenz.ssbx.json"), "--t-end"],
        &["check"],
        &["check", &example("lorenz.ssbx.json"), "extra"],
        &["describe", "eq.nothing"],
        &["schema", "model"],
        &["render", &example("pendulum.ssbx.json")],
        &["start-from", &example("pendulum.ssbx.json")],
        &["help", "nothing"],
        &["--errors", "yaml", "describe"],
    ];
    for args in usage {
        let out = simsandbox(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            err.starts_with("error: ") && err.contains("usage: simsandbox"),
            "{err}"
        );
    }
    // 3: a file that cannot be read or written.
    let missing = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("no-such-model.json");
    let missing = missing.to_string_lossy();
    for command in ["run", "check", "upgrade"] {
        let out = simsandbox(&[command, &missing]);
        assert_eq!(out.status.code(), Some(3), "{command}");
        assert!(out.stdout.is_empty());
    }
    let out = simsandbox(&["start-from", &missing, "--t", "1"]);
    assert_eq!(out.status.code(), Some(3));
    let unwritable = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("no-such-dir/out.json");
    let out = simsandbox(&[
        "upgrade",
        &example("lorenz.ssbx.json"),
        "--out",
        &unwritable.to_string_lossy(),
    ]);
    assert_eq!(out.status.code(), Some(3));
    // 1: the model cannot run.
    let bad = scratch(
        "bad-type.json",
        r#"{"format": 1, "blocks": [{"name": "a", "type": "eq.nothing"}]}"#,
    );
    assert_eq!(simsandbox(&["check", &bad]).status.code(), Some(1));
    assert_eq!(simsandbox(&["run", &bad]).status.code(), Some(1));
}

#[test]
fn errors_json_writes_one_object_per_line() {
    // A usage error, the option anywhere on the line.
    for args in [
        &["--errors", "json", "run", "--nope"][..],
        &["run", "--nope", "--errors", "json"],
        &["--errors=json", "run", "--nope"],
    ] {
        let out = simsandbox(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let lines = json_lines(&out);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0]["error"]["kind"], "usage");
        assert!(lines[0]["error"]["usage"]
            .as_str()
            .unwrap()
            .starts_with("usage: simsandbox run"));
    }
    let none = simsandbox(&["--errors", "json"]);
    assert_eq!(none.status.code(), Some(2));
    assert_eq!(json_lines(&none)[0]["error"]["kind"], "usage");

    // An input/output error names the file.
    let missing = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("no-such-run.run.json");
    let missing = missing.to_string_lossy();
    let out = simsandbox(&["--errors", "json", "run", &missing]);
    assert_eq!(out.status.code(), Some(3));
    let e = &json_lines(&out)[0]["error"];
    assert_eq!(
        (e["kind"].as_str(), e["file"].as_str()),
        (Some("io"), Some(&*missing))
    );

    // A model that cannot run: where each error is, from `check`.
    let bad = scratch(
        "bad-method-json.json",
        r#"{"format": 1, "blocks": [{"name": "a", "type": "eq.lorenz", "method": {"name": "leapfrog"}}]}"#,
    );
    for command in ["run", "check"] {
        let out = simsandbox(&["--errors", "json", command, &bad]);
        assert_eq!(out.status.code(), Some(1), "{command}");
        let lines = json_lines(&out);
        assert_eq!(lines.len(), 1);
        let e = &lines[0]["error"];
        assert_eq!(e["kind"], "model");
        assert_eq!(e["file"], bad.as_str());
        assert_eq!(e["errors"][0]["path"], "blocks[0].method", "{command}: {e}");
    }

    // Labels, notes and warnings: one object each.
    let out = simsandbox(&[
        "run",
        &example("lorenz.ssbx.json"),
        "--t-end",
        "0.1",
        "--errors",
        "json",
    ]);
    assert_eq!(out.status.code(), Some(0));
    let lines = json_lines(&out);
    assert!(
        lines.iter().any(|l| l["labels"]["speed"].is_string()),
        "{lines:?}"
    );
    let text = simsandbox(&["run", &example("lorenz.ssbx.json"), "--t-end", "0.1"]);
    assert_eq!(out.stdout, text.stdout);
    assert!(String::from_utf8_lossy(&text.stderr).starts_with("speed: "));

    let old = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../simsandbox-file/tests/old/adr-0014-single-view.json");
    let out = simsandbox(&["--errors", "json", "upgrade", &old.to_string_lossy()]);
    assert_eq!(out.status.code(), Some(0));
    let lines = json_lines(&out);
    assert!(lines.iter().any(|l| l["converted"]["message"]
        .as_str()
        .is_some_and(|m| m.starts_with("controls.view"))));
}

#[test]
fn a_model_using_models_that_does_not_work_is_checked_and_drawn() {
    // ADR 0125 point 8: every problem at its path, and marked in the image.
    let model = |inner: &str, from: &str| {
        format!(
            r#"{{"format": 1, "models": {{"car": {{
                "inputs": [{{"name": "push", "to": ["body.f"]}}],
                "outputs": [{{"name": "v", "from": "body.v"}}],
                "blocks": [{{"name": "body", "type": "eq.equations",
                    "equations": ["input f", {inner} "dv/dt = f - v"]}}]}}}},
              "blocks": [
                {{"name": "s", "type": "eq.equations", "equations": ["dx/dt = -x"]}},
                {{"name": "car1", "model": "car"}}],
              "connections": [{{"from": "{from}", "to": "car1.push"}}]}}"#
        )
    };
    let bad = scratch("broken-use.json", &model(r#""input drag","#, "motor.w"));
    let report = json(&simsandbox(&["check", &bad]));
    let paths: Vec<&str> = report["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["models.car.blocks[0]", "connections[0].from"]);
    let good = scratch("working-use.json", &model("", "s.x"));
    let draw = |file: &str, png: &str| {
        let out = std::env::temp_dir().join(format!("{}-{png}", std::process::id()));
        let shown = simsandbox(&["render", file, "--diagram", "--out", out.to_str().unwrap()]);
        assert!(shown.status.success(), "{shown:?}");
        let bytes = std::fs::read(&out).unwrap();
        std::fs::remove_file(&out).unwrap();
        bytes
    };
    assert_ne!(draw(&bad, "bad.png"), draw(&good, "good.png"));
}

#[test]
fn check_reports_every_block_and_wire_error() {
    let bad = scratch(
        "several-errors.json",
        r#"{"format": 1, "blocks": [
            {"name": "a", "type": "eq.lorenz", "method": {"name": "leapfrog"}},
            {"name": "b", "type": "eq.nothing"},
            {"name": "c", "type": "eq.coupled_oscillator"},
            {"name": "d", "type": "eq.equations", "equations": ["x' = = 1"]}],
          "connections": [
            {"from": "a.xyz", "to": "c.neighbor_x"},
            {"from": "c.x", "to": "c.nope"}]}"#,
    );
    let out = simsandbox(&["check", &bad]);
    assert_eq!(out.status.code(), Some(1));
    let report = json(&out);
    assert_eq!(report["ok"], false);
    let paths: Vec<&str> = report["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["path"].as_str().unwrap())
        .collect();
    // The wire from the failed block `a` is not checked.
    assert_eq!(
        paths,
        [
            "blocks[0].method",
            "blocks[1].type",
            "blocks[3].equations",
            "connections[1]"
        ]
    );
}

/// A run file for `model` with these recorded events (`[t, key, value]`).
fn run_file(name: &str, model: &str, track: Value) -> String {
    let run = serde_json::json!({
        "format": 1, "model": model, "model_hash": "made by hand", "track": track
    });
    scratch(name, &run.to_string())
}

/// One output of `run --format json`, as bits.
fn bits(out: &Output, name: &str) -> Vec<u64> {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    json(out)["outputs"][name]["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap().to_bits())
        .collect()
}

#[test]
fn a_grab_in_a_run_file_replays_headless_and_older_runs_never_pick() {
    // ADR 0093 point 6: a scene's grab is recorded as its input.pointer's
    // x, y, down and picked; headless, a run file gives the same events.
    let model = example("pendulum-grab.ssbx.json");
    let grab = run_file(
        "grab.run.json",
        &model,
        serde_json::json!([
            [0.2, "hand.x", 1.0],
            [0.2, "hand.y", 0.0],
            [0.2, "hand.down", 1.0],
            [0.2, "hand.picked", 0.0],
            [0.6, "hand.down", 0.0],
            [0.6, "hand.picked", -1.0]
        ]),
    );
    let run = |extra: &[&str]| {
        let mut args = vec!["run", &model, "--t-end", "1", "--format", "json"];
        args.extend_from_slice(extra);
        simsandbox(&args)
    };
    let alone = run(&[]);
    let grabbed = run(&["--inputs", &grab]);
    assert_ne!(bits(&grabbed, "bob.theta"), bits(&alone, "bob.theta"));
    // The run file itself replays the same, bit for bit.
    let itself = simsandbox(&["run", &grab, "--t-end", "1", "--format", "json"]);
    assert_eq!(bits(&itself, "bob.theta"), bits(&grabbed, "bob.theta"));
    // Held exactly from the first step at or after 0.2 to the one at 0.6.
    let out = json(&grabbed);
    let t: Vec<f64> = out["index"]["t"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    let held = &out["outputs"]["bob.held"]["values"];
    for (k, t) in t.iter().enumerate() {
        let want = if (0.2 + 1e-9..0.6 + 1e-9).contains(t) {
            1.0
        } else {
            0.0
        };
        assert_eq!(held[k].as_f64(), Some(want), "t = {t}");
    }
    // A run made before `picked` (x, y and down only) reads it as -1
    // throughout: pressed, but on nothing, so the model does not pull.
    let older = run_file(
        "older.run.json",
        &model,
        serde_json::json!([
            [0.2, "hand.x", 1.0],
            [0.2, "hand.down", 1.0],
            [0.6, "hand.down", 0.0]
        ]),
    );
    let older = run(&["--inputs", &older]);
    let picked = &json(&older)["outputs"]["hand.picked"]["values"];
    assert!(picked.as_array().unwrap().iter().all(|v| v == -1.0));
    assert_eq!(bits(&older, "bob.theta"), bits(&alone, "bob.theta"));
}

#[test]
fn check_refuses_a_scene_layer_grabbing_with_no_input_pointer() {
    let text = std::fs::read_to_string(example("pendulum-grab.ssbx.json"))
        .unwrap()
        .replace("\"grab\": \"hand\"", "\"grab\": \"bob\"");
    let out = simsandbox(&["check", &scratch("grab-bob.json", &text)]);
    let report = json(&out);
    let warnings = report["warnings"].as_array().unwrap();
    assert!(
        warnings.iter().any(|w| w
            == "controls.views[0]: layers[3].grab: no input.pointer block 'bob' (grabbing sends the pointer to one); not drawn"),
        "{warnings:?}"
    );
    // `describe` gives the pointer's fourth output.
    let d = json(&simsandbox(&["describe", "input.pointer"]));
    let outputs: Vec<&str> = d["interface"]["ports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(outputs, ["x", "y", "down", "picked"]);
    let picked = &d["interface"]["params"][3];
    assert_eq!(
        (picked["name"].as_str(), picked["default"].as_f64()),
        (Some("picked"), Some(-1.0))
    );
}

#[test]
fn the_cartpole_balances_and_a_grab_replays_headless() {
    // ADR 0103 and ADR 0105: the mechanism with a typed controller, one
    // fused ODE; a grab of the pole from a run file, replayed bit for bit.
    let model = example("cartpole.ssbx.json");
    let report = json(&simsandbox(&["check", &model]));
    assert_eq!(report["ok"], true, "{report}");
    let groups = report["fused_groups"].as_array().unwrap();
    assert!(groups.iter().any(|g| g["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b == "cartpole")
        && g["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b == "control")));
    let grab = run_file(
        "cartpole-grab.run.json",
        &model,
        serde_json::json!([
            [0.5, "hand.x", 0.6],
            [0.5, "hand.y", 0.6],
            [0.5, "hand.down", 1.0],
            [0.5, "hand.picked", 0.0],
            [1.0, "hand.down", 0.0],
            [1.0, "hand.picked", -1.0]
        ]),
    );
    let run = |extra: &[&str]| {
        let mut args = vec!["run", &model, "--t-end", "6", "--format", "json"];
        args.extend_from_slice(extra);
        simsandbox(&args)
    };
    let alone = run(&[]);
    let grabbed = run(&["--inputs", &grab]);
    // A model using models (the grab spring, ADR 0115) gives its results
    // under `models["."]`, run alone or replaying a run file.
    let angle = |out: &Output| -> Vec<f64> {
        json(out)["models"]["."]["outputs"]["cartpole.hinge_angle"]["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect()
    };
    let (a, g) = (angle(&alone), angle(&grabbed));
    assert_ne!(a, g, "the grab moves the pole");
    // Pulled over by the hand, then caught: upright again by 6 s.
    let pulled = g.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    assert!(pulled > 0.15, "{pulled}");
    assert!(a.last().unwrap().abs() < 1e-3 && g.last().unwrap().abs() < 1e-3);
    let itself = simsandbox(&["run", &grab, "--t-end", "6", "--format", "json"]);
    assert_eq!(
        angle(&itself)
            .iter()
            .map(|v| v.to_bits())
            .collect::<Vec<_>>(),
        g.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );
}

#[test]
fn a_mechanism_is_described_and_its_rows_are_checked_at_their_path() {
    let d = json(&simsandbox(&["describe", "mech.planar"]));
    let text = d.to_string();
    assert!(
        text.contains("<joint>_angle0"),
        "the reference is given whole"
    );
    let model = std::fs::read_to_string(example("cartpole.ssbx.json"))
        .unwrap()
        .replace("\"parent\": \"cart\"", "\"parent\": \"carriage\"");
    let out = simsandbox(&["check", &scratch("cartpole-bad.json", &model)]);
    let report = json(&out);
    assert_eq!(report["ok"], false);
    assert!(report.to_string().contains("bodies[1].parent"), "{report}");
    // Only a mechanism has bodies.
    let wrong = std::fs::read_to_string(example("cartpole.ssbx.json"))
        .unwrap()
        .replace("\"type\": \"mech.planar\"", "\"type\": \"eq.lorenz\"");
    let out = simsandbox(&["check", &scratch("lorenz-bodies.json", &wrong)]);
    assert!(
        json(&out).to_string().contains("blocks[1].bodies"),
        "{}",
        json(&out)
    );
}

#[test]
fn explain_prints_the_models_card() {
    // ADR 0107: generated from the file; Markdown by default, JSON on ask.
    let model = example("cartpole.ssbx.json");
    let out = simsandbox(&["explain", &model]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    for wanted in [
        "# cartpole",
        "## Key parameters (pinned by the model)",
        "### control — controller (`eq.equations`)",
        "| `k1` | -10.0 N/m | tuning | gain on the cart's position |",
        "- control → cartpole: F → slider_force",
        "- grab → cartpole: fx → pole_fx, fy → pole_fy",
    ] {
        assert!(text.contains(wanted), "lacks {wanted:?}:\n{text}");
    }
    let card = json(&simsandbox(&["explain", &model, "--format", "json"]));
    let part = |name: &str| {
        card["parts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(part("cartpole")["role"], "system");
    assert_eq!(part("grab")["role"], "model");
    // A model that cannot load fails as check does; a bad format is usage.
    let bad = scratch(
        "explain-bad.json",
        r#"{"format": 1, "blocks": [{"name": "a", "type": "eq.nope"}]}"#,
    );
    assert_eq!(simsandbox(&["explain", &bad]).status.code(), Some(1));
    assert_eq!(
        simsandbox(&["explain", &model, "--format", "html"])
            .status
            .code(),
        Some(2)
    );
}

#[test]
fn a_view_file_is_checked_and_drawn_in_place_of_the_models_views() {
    // ADR 0113 step 4.
    let views = example("cartpole-sketch.ssbv.json");
    let report = json(&simsandbox(&["check", &views]));
    assert_eq!(report["ok"], true, "{report}");
    assert_eq!(report["view_file"], true);
    assert_eq!(report["views"], 2);
    assert!(report["templates"]["stick"]["inputs"]["theta"].is_object());
    let model = example("cartpole.ssbx.json");
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("sketch.png")
        .to_string_lossy()
        .into_owned();
    let r = simsandbox(&[
        "render", &model, "--views", &views, "--out", &out, "--t-end", "0.1",
    ]);
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    assert!(std::fs::metadata(&out).unwrap().len() > 0);
    // A view file that does not read fails as a model does.
    let bad = scratch("bad.ssbv.json", r#"{"format": 1, "blocks": []}"#);
    let r = simsandbox(&["render", &model, "--views", &bad, "--out", &out]);
    assert_eq!(r.status.code(), Some(1));
    assert_eq!(simsandbox(&["check", &bad]).status.code(), Some(1));
}

#[test]
fn explain_shows_one_level_and_opens_a_part() {
    // ADR 0110: each used model is one part; --part and --depth go in.
    let model = example("platoon.ssbx.json");
    let out = simsandbox(&["explain", &model]);
    let text = String::from_utf8_lossy(&out.stdout);
    for wanted in [
        "### car2 — model `follower`",
        "| `mass` | 1500.0 kg | Mass of the car |",
        "Inputs: `lead` ← `car1/v`.",
        "Inside: car, control (its own card: `--part car2`).",
    ] {
        assert!(text.contains(wanted), "lacks {wanted:?}:\n{text}");
    }
    assert!(!text.contains("car2/car —"), "{text}");
    let inner = json(&simsandbox(&[
        "explain", &model, "--part", "car2", "--format", "json",
    ]));
    assert_eq!(inner["title"], "platoon > car2");
    let deep = json(&simsandbox(&[
        "explain", &model, "--depth", "2", "--format", "json",
    ]));
    assert_eq!(deep["parts"][1]["card"]["parts"][0]["path"], "car2/car");
    let missing = simsandbox(&["explain", &model, "--part", "car9"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("car1, car2, car3"));
    assert_eq!(
        simsandbox(&["explain", &model, "--depth", "0"])
            .status
            .code(),
        Some(2)
    );
}

#[test]
fn check_for_an_agent_asks_for_notes_on_what_it_made() {
    // ADR 0107: plain check passes; --agent fails at each missing note's
    // path, and passes once they are written.
    let bare = scratch(
        "agent-bare.json",
        r#"{"format": 1, "agent": true, "blocks": [{"name": "decay", "type": "eq.equations",
            "agent": true, "params": {"k": 2}, "equations": ["dx/dt = -k*x"]}]}"#,
    );
    assert!(simsandbox(&["check", &bare]).status.success());
    let out = simsandbox(&["check", &bare, "--agent"]);
    assert_eq!(out.status.code(), Some(1));
    let paths: Vec<String> = json(&out)["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["path"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        paths,
        [
            "description",
            "blocks[0].notes.purpose",
            "blocks[0].notes.reasons.k",
            "blocks[0].equations"
        ]
    );
    let noted = scratch(
        "agent-noted.json",
        r#"{"format": 1, "agent": true, "description": "Exponential decay.",
            "blocks": [{"name": "decay", "type": "eq.equations", "agent": true, "params": {"k": 2},
            "notes": {"purpose": "x decays at rate k", "reasons": {"k": "a half-life near 0.35 s"}},
            "equations": ["param k [1/s] = 1  # the decay rate", "dx/dt = -k*x [1/s]"]}]}"#,
    );
    let out = simsandbox(&["check", &noted, "--agent"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let card = String::from_utf8_lossy(&simsandbox(&["explain", &noted]).stdout).to_string();
    assert!(
        card.contains("Made or last changed by an AI agent") && card.contains("Why these values")
    );
}

#[test]
fn render_draws_a_diagrams_components() {
    // The Structure lens (ADR 0108): each node its header, the wires
    // between two nodes one bundle.
    let out_path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("components.png");
    let out_s = out_path.to_string_lossy().into_owned();
    let cartpole = example("cartpole.ssbx.json");
    let out = simsandbox(&[
        "render",
        &cartpole,
        "--diagram",
        "--components",
        "--out",
        &out_s,
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(std::fs::read(&out_path).unwrap().starts_with(b"\x89PNG"));
    // Arranged by role, the file unchanged.
    let before = std::fs::read(&cartpole).unwrap();
    let out = simsandbox(&[
        "render",
        &cartpole,
        "--diagram",
        "--arrange",
        "--components",
        "--out",
        &out_s,
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(&cartpole).unwrap(), before);
    let out = simsandbox(&["render", &cartpole, "--arrange", "--out", &out_s]);
    assert_eq!(out.status.code(), Some(2));
    // Wired ports only.
    let out = simsandbox(&["render", &cartpole, "--diagram", "--wired", "--out", &out_s]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = simsandbox(&["render", &cartpole, "--wired", "--out", &out_s]);
    assert_eq!(out.status.code(), Some(2));
    // Without --diagram it is a usage error.
    let out = simsandbox(&["render", &cartpole, "--components", "--out", &out_s]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("add --diagram"));
}

#[test]
fn sources_lists_what_fits_a_target_and_what_goes_between_blocks() {
    let cartpole = example("cartpole.ssbx.json");
    let out = simsandbox(&["sources", &cartpole, "cartpole.slider_force"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let from: Vec<String> = json(&out)
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["from"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(from, ["control.F", "grab/fx", "grab/fy"]);
    let out = simsandbox(&["sources", &cartpole, "control", "--from", "cartpole"]);
    assert!(out.status.success());
    assert!(json(&out)
        .as_array()
        .unwrap()
        .iter()
        .all(|p| p["to"].as_str().unwrap().starts_with("control.")));
    let out = simsandbox(&["sources", &cartpole, "cartpole.nothing"]);
    assert_eq!(out.status.code(), Some(1));
    let out = simsandbox(&["sources", &cartpole]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn explain_gives_a_blocks_definition_with_its_values() {
    // The Definitions projection (ADR 0108), headless.
    let cartpole = example("cartpole.ssbx.json");
    let out = simsandbox(&["explain", &cartpole, "--definition", "control"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let d = json(&out);
    assert_eq!(d["kind"], "equations");
    let k1 = d["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["name"] == "k1")
        .unwrap();
    assert_eq!(
        (k1["what"].as_str(), k1["unit"].as_str()),
        (Some("param"), Some("N/m"))
    );
    let out = simsandbox(&["explain", &cartpole, "--definition", "cartpole"]);
    assert_eq!(json(&out)["kind"], "bodies");
    let out = simsandbox(&["explain", &cartpole, "--definition", "nothing"]);
    assert_eq!(out.status.code(), Some(1));
    // One inside a model it uses, by its path: as text, and drawn.
    let two = example("two-cartpoles.ssbx.json");
    let inner = json(&simsandbox(&[
        "explain",
        &two,
        "--definition",
        "left/cartpole",
    ]));
    assert_eq!(inner["kind"], "bodies");
    assert_eq!(inner["written"]["inside"], "left");
    assert!(inner["written"]["file"]
        .as_str()
        .unwrap()
        .ends_with("cartpole.ssbx.json"));
    let png = std::env::temp_dir().join(format!("simsandbox-inner-{}.png", std::process::id()));
    let shown = png.to_string_lossy().into_owned();
    let out = simsandbox(&[
        "render",
        &two,
        "--definition",
        "left/cartpole",
        "--out",
        &shown,
    ]);
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{said}");
    std::fs::remove_file(&png).unwrap();
    // No block: the model's own (ADR 0118 point 4).
    let out = simsandbox(&["explain", &cartpole, "--definition", ""]);
    let own = json(&out);
    assert_eq!(own["kind"], "own");
    assert_eq!(own["outputs"][0]["name"], "x");
    // A filter by its node's name (ADR 0118 point 6).
    let osc = example("coupled-oscillators.ssbx.json");
    let energy = json(&simsandbox(&[
        "explain",
        &osc,
        "--definition",
        "filter:energy",
    ]));
    assert_eq!(
        (energy["kind"].as_str(), energy["type"].as_str()),
        (Some("filter"), Some("expression"))
    );
}

#[test]
fn the_cartpole_in_three_parts_runs_as_in_one() {
    // ADR 0115 step 4: the example as its mechanism, its law and a grab
    // spring used from a model gives the numbers of the single controller
    // it replaced (the platform hashes' fixture), every column bit for bit,
    // alone and with a grab.
    let one = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/pinned/cartpole-one-controller.ssbx.json")
        .to_string_lossy()
        .into_owned();
    let three = example("cartpole.ssbx.json");
    let track = serde_json::json!([
        [0.5, "hand.x", 0.6],
        [0.5, "hand.y", 0.6],
        [0.5, "hand.down", 1.0],
        [0.5, "hand.picked", 0.0],
        [1.0, "hand.down", 0.0],
        [1.0, "hand.picked", -1.0]
    ]);
    let table = |out: &Output| -> (Vec<String>, Vec<Vec<String>>) {
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let mut rows = text
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .map(|l| l.split(',').map(str::to_string).collect::<Vec<_>>());
        let head = rows.next().unwrap();
        (head, rows.collect())
    };
    // The spring's outputs moved from the controller into the use.
    let renamed = |name: &str| match name {
        "control.held" | "control.cx" | "control.cy" | "control.fx" | "control.fy" => {
            name.replacen("control.", "grab/spring.", 1)
        }
        _ => name.to_string(),
    };
    for grabbed in [false, true] {
        let run = |model: &str, file: &str| {
            let mut args = vec![
                "run".to_string(),
                model.to_string(),
                "--t-end".into(),
                "6".into(),
            ];
            if grabbed {
                args.push("--inputs".into());
                args.push(run_file(file, model, track.clone()));
            }
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            table(&simsandbox(&args))
        };
        let (h1, r1) = run(&one, "one-grab.run.json");
        let (h3, r3) = run(&three, "three-grab.run.json");
        assert_eq!(r1.len(), r3.len());
        for (i, name) in h1.iter().enumerate() {
            let j = h3
                .iter()
                .position(|n| *n == renamed(name))
                .unwrap_or_else(|| panic!("{name} missing from {h3:?}"));
            assert!(
                r1.iter().zip(&r3).all(|(a, b)| a[i] == b[j]),
                "{name} differs (grabbed: {grabbed})"
            );
        }
    }
}

/// What an agent's parts reach inside a separate model file is a problem
/// for `--agent` (ADR 0110 point 7), and a warning for anyone else.
#[test]
fn check_for_an_agent_refuses_reaching_inside_a_model_file() {
    let used = scratch(
        "reached.ssbx.json",
        r#"{"format": 1, "blocks": [{"name": "s", "type": "eq.equations",
            "equations": ["param k = 4", "state x = 1", "dx/dt = -k*x"]}]}"#,
    );
    let file = PathBuf::from(&used);
    let file = file.file_name().unwrap().to_str().unwrap();
    let model = |agent: bool| {
        format!(
            r#"{{"format": 1, "run": {{"t_end": 0.3}}, "blocks": [
                {{"name": "a", "file": "{file}", "params": {{"s.k": 2.0}}, "agent": {agent},
                  "notes": {{"purpose": "the part tried", "reasons": {{"s.k": "slower"}}}}}},
                {{"name": "g", "type": "eq.equations", "equations": ["input u", "y = 2*u"]}}],
              "connections": [{{"from": "a/s.x", "to": "g.u", "agent": {agent}}}]}}"#
        )
    };
    let theirs = scratch("reaching-agent.json", &model(true));
    let out = simsandbox(&["check", &theirs, "--agent"]);
    assert_eq!(out.status.code(), Some(1));
    let report = json(&out);
    let paths: Vec<&str> = report["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        ["blocks[0].params.s.k", "connections[0].from"],
        "{report}"
    );
    assert_eq!(report["agent"]["reaching"], 2);
    let warned = |report: &Value| {
        let all = report["warnings"].to_string();
        all.matches("inside the model file").count()
    };
    assert_eq!(warned(&report), 0, "said once: {report}");
    // Without --agent, and for a person's parts with it: warnings.
    let person = scratch("reaching-person.json", &model(false));
    for args in [vec!["check", &theirs], vec!["check", &person, "--agent"]] {
        let out = simsandbox(&args);
        let report = json(&out);
        assert!(out.status.success(), "{report}");
        assert_eq!(warned(&report), 2, "{report}");
    }
}

/// `--native` builds what a run needs before it starts (ADR 0089 point 1),
/// changes no result, and says so where it cannot.
#[test]
fn native_code_is_built_for_the_run_that_asks() {
    let cache = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("native-cache-{}", std::process::id()));
    let cache = cache.to_string_lossy().into_owned();
    let run = |args: &[&str], path: Option<&str>| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_simsandbox"));
        // The option wins over the variable.
        c.args(args)
            .env("SIMSANDBOX_CACHE", &cache)
            .env("SIMSANDBOX_NATIVE", "off");
        if let Some(p) = path {
            c.env("PATH", p);
        }
        c.output().expect("the binary runs")
    };
    let model = scratch(
        "native.json",
        r#"{"format": 1, "run": {"dt": 0.1, "t_end": 0.5}, "blocks": [{"name": "heat",
            "type": "eq.equations", "method": {"name": "rk4"}, "equations": [
            "grid x [m] = 0 .. 1, 64", "grid y [m] = 0 .. 1, 64", "param a [m^2/s] = 1e-4", "param p [m] = 0.5", "param q [m] = 0.3", "param w [m] = 0.1",
            "state u[x, y] = exp(-((x - p)^2 + (y - q)^2)/w^2)",
            "du/dt = a*lap(u)", "level = mean(u)"]}]}"#,
    );
    let plain = run(&["run", &model], None);
    assert!(
        plain.status.success(),
        "{}",
        String::from_utf8_lossy(&plain.stderr)
    );
    // Without a toolchain: said, and run all the same.
    let bare = run(&["--native", "run", &model], Some("/nonexistent"));
    let said = String::from_utf8_lossy(&bare.stderr).into_owned();
    assert!(
        bare.status.success() && said.contains("no Rust toolchain"),
        "{said}"
    );
    assert_eq!(bare.stdout, plain.stdout);
    let has_cargo = Command::new("cargo").arg("--version").output();
    if !has_cargo.is_ok_and(|o| o.status.success()) {
        eprintln!("no cargo: native code not tested");
        return;
    }
    let native = run(&["run", &model, "--native"], None);
    let said = String::from_utf8_lossy(&native.stderr).into_owned();
    assert!(
        native.status.success() && !said.contains("native code"),
        "{said}"
    );
    assert_eq!(native.stdout, plain.stdout, "the same bits");
    let report = json(&run(&["check", &model, "--native"], None));
    assert_eq!(report["code"]["heat"], "native", "{report}");
    let _ = std::fs::remove_dir_all(&cache);
}

/// A model reads outside its project folder only what `--allow-read` or
/// `SIMSANDBOX_READ` grants (ADR 0092), for every command.
#[test]
fn folders_outside_the_project_are_granted_on_the_command_line() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("allow-read-{}", std::process::id()));
    std::fs::create_dir_all(root.join("models")).unwrap();
    std::fs::create_dir_all(root.join("data")).unwrap();
    std::fs::write(root.join("data/wind.csv"), "t,v\n0,1\n1,3\n").unwrap();
    let model = root.join("models/m.ssbx.json");
    std::fs::write(
        &model,
        r#"{"format": 1, "run": {"dt": 0.5, "t_end": 1}, "blocks": [
            {"name": "w", "type": "input.file", "settings": {"file": "../data/wind.csv"}}]}"#,
    )
    .unwrap();
    let (model, data) = (model.to_str().unwrap(), root.join("data"));
    let data = data.to_str().unwrap();

    let refused = simsandbox(&["run", model]);
    assert_eq!(refused.status.code(), Some(1));
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(said.contains("--allow-read "), "{said}");
    let report = json(&simsandbox(&["check", model]));
    assert_eq!(report["errors"][0]["path"], "blocks[0].settings.file");
    assert_eq!(report["reads"][0]["in"], "refused");

    let granted = simsandbox(&["--allow-read", data, "run", model]);
    assert!(granted.status.success());
    let after = simsandbox(&["check", model, &format!("--allow-read={data}")]);
    assert_eq!(json(&after)["reads"][0]["in"], "granted");
    let by_environment = Command::new(env!("CARGO_BIN_EXE_simsandbox"))
        .args(["run", model])
        .env("SIMSANDBOX_READ", data)
        .output()
        .unwrap();
    assert_eq!(by_environment.stdout, granted.stdout);

    let missing = simsandbox(&["run", model, "--allow-read", "/no/such/folder"]);
    assert_eq!(missing.status.code(), Some(2));
    std::fs::remove_dir_all(root).unwrap();
}

/// A plugin (ADR 0123) described, tested and used.
#[test]
fn a_plugin_is_described_tested_and_used() {
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../simsandbox-session/tests/plugins"
    );
    let springs = format!("{folder}/springs");
    let d = json(&simsandbox(&["describe", &springs]));
    assert_eq!(d["package"], "springs");
    assert!(d["models"]["damped"]["params"].is_array());
    let t = json(&simsandbox(&["plugin", "test", &springs]));
    assert_eq!(t["ok"], true, "{t}");
    let run = simsandbox(&["run", &format!("{folder}/two-springs.ssbx.json")]);
    assert!(run.status.success());
    let schema = json(&simsandbox(&["schema", "plugin"]));
    assert_eq!(schema["properties"]["format"]["const"], 1);
    // A new one, which works.
    let root = std::env::temp_dir().join(format!("new-plugin-{}", std::process::id()));
    let new = root.join("heater");
    let new = new.to_str().unwrap();
    let made = json(&simsandbox(&["plugin", "new", new, "rust"]));
    assert!(made["build"].as_str().unwrap().starts_with("rustc "));
    assert_eq!(
        json(&simsandbox(&["plugin", "test", new]))["package"],
        "heater"
    );
    assert_eq!(
        simsandbox(&["plugin", "new", new]).status.code(),
        Some(3),
        "there already"
    );
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(
        simsandbox(&["plugin", "new", new, "basic"]).status.code(),
        Some(2)
    );
    // Not a plugin, and not an action.
    assert_eq!(
        simsandbox(&["plugin", "test", folder]).status.code(),
        Some(3)
    );
    assert_eq!(
        simsandbox(&["plugin", "make", &springs]).status.code(),
        Some(2)
    );
}

/// A plugin whose code is a program (ADR 0126): allowed once, by what it
/// holds, in the user's settings.
#[test]
fn a_plugins_program_runs_once_allowed() {
    let root = std::env::temp_dir().join(format!("program-plugin-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let (new, settings) = (root.join("heater"), root.join("settings"));
    let folder = new.to_str().unwrap();
    let command = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_simsandbox"))
            .env("SIMSANDBOX_SETTINGS", &settings)
            .args(args)
            .output()
            .unwrap()
    };
    let made = json(&command(&["plugin", "new", folder, "python"]));
    assert_eq!(made["build"], "simsandbox plugin allow . --while-changing");
    let model = new.join("tests/cooling.ssbx.json");
    let model = model.to_str().unwrap();
    let runs = |more: &[&str]| {
        let o = command(&[&["run", model], more].concat());
        let said = String::from_utf8_lossy(&o.stderr).into_owned();
        assert!(o.status.success() || said.contains("to run here"), "{said}");
        o.status.success()
    };
    assert!(!runs(&[]));
    let checked = json(&command(&["check", model]));
    assert_eq!(checked["ok"], true, "{checked}");
    assert_eq!(checked["unavailable"][0]["blocks"][0], "body");
    // For one command, and then it is not.
    assert!(runs(&["--allow-program", folder]));
    assert!(!runs(&[]));
    // By what it holds.
    assert!(command(&["plugin", "allow", folder]).status.success());
    assert!(runs(&[]));
    let list = json(&command(&["plugin", "allowed"]));
    assert_eq!(list["allowed"][0]["package"], "heater 0.1.0");
    let code = std::fs::read_to_string(new.join("cooling.py")).unwrap();
    std::fs::write(new.join("cooling.py"), format!("{code}\n# Changed.\n")).unwrap();
    assert!(!runs(&[]));
    let said = command(&["run", model]).stderr;
    assert!(String::from_utf8_lossy(&said).contains("is not what was allowed"));
    // Whatever it holds.
    assert!(command(&["plugin", "allow", folder, "--while-changing"])
        .status
        .success());
    assert!(runs(&[]));
    std::fs::write(new.join("cooling.py"), &code).unwrap();
    assert!(runs(&[]));
    assert_eq!(json(&command(&["plugin", "test", folder]))["ok"], true);
    // Taken back, all there is of it.
    let gone = json(&command(&["plugin", "disallow", "heater"]));
    assert_eq!(gone["no_longer_allowed"].as_array().unwrap().len(), 2);
    assert!(!runs(&[]));
    assert!(!command(&["plugin", "disallow", "heater"]).status.success());
    // One chosen for it, and one that is none.
    let none = command(&["plugin", "allow", folder, "--program", model]);
    assert_eq!(none.status.code(), Some(3));
    let springs = format!(
        "{}/../../examples/plugins/spring",
        env!("CARGO_MANIFEST_DIR")
    );
    let o = command(&["plugin", "allow", &springs]);
    assert!(String::from_utf8_lossy(&o.stderr).contains("runs no program"));
    let python = simsandbox(&["plugin", "header", "python"]);
    assert!(String::from_utf8_lossy(&python.stdout).contains("def run("));
    std::fs::remove_dir_all(root).unwrap();
}

/// A plugin's block (ADR 0123 step 2) from the command line, its limits
/// given as options.
#[test]
fn a_plugins_block_is_described_run_and_limited() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/plugins");
    let d = json(&simsandbox(&["describe", &format!("{folder}/spring")]));
    assert_eq!(d["blocks"]["spring"]["interface"]["states"], 2);
    let model = format!("{folder}/spring.ssbx.json");
    let run = simsandbox(&["run", &model, "--plugin-time", "2.5"]);
    assert!(run.status.success());
    // A module of two pages does not fit in no memory at all.
    let run = simsandbox(&["--plugin-memory=0", "run", &model]);
    assert_eq!(run.status.code(), Some(1));
    let wrong = simsandbox(&["--plugin-time", "long", "run", &model]);
    assert_eq!(wrong.status.code(), Some(2));
    // Named from where the command runs, by every reader of the file.
    let drawn = |model: &str| {
        let out = std::env::temp_dir().join(format!("plugin-{}.png", std::process::id()));
        let o = std::process::Command::new(env!("CARGO_BIN_EXE_simsandbox"))
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .args(["render", model, "--diagram", "--out", out.to_str().unwrap()])
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
        let png = std::fs::read(&out).unwrap();
        std::fs::remove_file(out).unwrap();
        png
    };
    assert_eq!(drawn("examples/plugins/spring.ssbx.json"), drawn(&model));
    let c = simsandbox(&["plugin", "header"]);
    assert!(String::from_utf8_lossy(&c.stdout).contains("SIMSANDBOX_BLOCK"));
    let rust = simsandbox(&["plugin", "header", "rust"]);
    assert!(String::from_utf8_lossy(&rust.stdout).contains("pub struct Call"));
}
