//! Plugins' blocks in programs (ADR 0126): the example package in Python,
//! the template, and packages written badly on purpose. They need Python,
//! with or without numpy.

use serde_json::{json, Value};
use simsandbox_core::block::Exactness;
use simsandbox_core::reading::{self, Context};
use simsandbox_plugins::{limits, template, PYTHON_MODULE};
use simsandbox_session::describe::check;
use simsandbox_session::examples::registry;
use simsandbox_session::run::{model_hash, run};
use simsandbox_session::Session;
use std::path::{Path, PathBuf};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins")
}

/// Run `f` as for a model saved in `folder` that is to be run, every
/// package in it allowed.
fn computing<T>(folder: &Path, f: impl FnOnce() -> T) -> T {
    let packages: Vec<PathBuf> = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().path())
        .chain([folder.into()])
        .collect();
    let context = Context::open(Some(folder), &[]).with_programs(true, &packages);
    reading::with(context, f)
}

/// The same, nothing allowed.
fn refused<T>(folder: &Path, f: impl FnOnce() -> T) -> T {
    let context = Context::open(Some(folder), &[]).with_programs(true, &[]);
    reading::with(context, f)
}

fn last(folder: &Path, v: &Value, signal: &str) -> Result<u64, String> {
    let r = computing(folder, || run(&v.to_string(), &registry(), None, None))?;
    let o = r.outputs.into_iter().find(|o| o.name == signal);
    let o = o.unwrap_or_else(|| panic!("no {signal}"));
    Ok(o.values.last().unwrap().to_bits())
}

/// A package `name` in a folder of its own, made by `code` in Python.
fn package(name: &str, block: Value, code: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("plugin-programs")
        .join(name)
        .join("p");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("simsandbox_plugin.py"), PYTHON_MODULE).unwrap();
    let code = format!("from simsandbox_plugin import run\n{code}\nrun()\n");
    std::fs::write(folder.join("b.py"), code).unwrap();
    let m = json!({"format": 1, "name": name, "version": "1", "summary": "Made for a test.",
        "license": "MIT", "blocks": {"b": block}, "code": {"contract": 1,
            "process": {"program": "python3", "args": ["b.py"], "needs": "Python"}}});
    std::fs::write(folder.join("plugin.json"), m.to_string()).unwrap();
    folder
}

const SHOWS: &str = "
def b_init(c): pass
def b_outputs(c): c.y[0] = c.x[0]
";

/// A block that steps itself by `step`, its output its state.
fn stepping(name: &str, step: &str) -> PathBuf {
    let block = json!({"summary": "Steps itself.", "outputs": [{"name": "y"}], "states": ["x"],
        "exactness": "here",
        "method": {"name": "own", "speed": "realtime", "accuracy": "qualitative"}});
    package(name, block, &format!("{SHOWS}{step}"))
}

/// A model of the block of `package`, beside it.
fn model() -> Value {
    json!({"format": 1, "plugins": {"p": "p"}, "run": {"dt": 0.1, "t_end": 1},
           "blocks": [{"name": "it", "type": "p.b"}]})
}

fn beside(package: &Path) -> &Path {
    package.parent().unwrap()
}

fn run_error(package: &Path) -> String {
    last(beside(package), &model(), "it.y").expect_err("it fails")
}

#[test]
fn the_example_and_the_template_pass_their_tests() {
    let new = Path::new(env!("CARGO_TARGET_TMPDIR")).join("new-python-plugin");
    let _ = std::fs::remove_dir_all(&new);
    template::create(&new, template::Language::Python).unwrap();
    for folder in [&examples().join("rod"), &new] {
        let r = computing(folder, || {
            simsandbox_session::plugins::test(folder, &registry())
        });
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["warnings"], json!([]), "{r}");
    }
    // The helper an author has is the one of this version.
    let copied = std::fs::read_to_string(examples().join("rod/simsandbox_plugin.py")).unwrap();
    assert_eq!(
        copied.replace("\r\n", "\n"),
        PYTHON_MODULE.replace("\r\n", "\n")
    );
    let text = std::fs::read_to_string(examples().join("rod.ssbx.json")).unwrap();
    let r = reading::in_folder(Some(&examples()), || {
        simsandbox_session::describe::check_with(&text, &registry(), true)
    });
    assert_eq!(
        (&r["ok"], &r["warnings"]),
        (&json!(true), &json!([])),
        "{r}"
    );
}

/// Equations in a program are solved with typed ones, to the same bits as
/// if all were typed.
#[test]
fn a_programs_equations_are_solved_with_their_neighbours() {
    let block = json!({"summary": "A spring.", "inputs": [{"name": "push", "unit": "m/s^2"}],
        "outputs": [{"name": "x", "unit": "m"}], "exactness": "here",
        "states": ["x", "v"], "params": [
            {"name": "k", "unit": "1/s^2", "default": 4, "range": [0, 9]}]});
    let p = package(
        "spring",
        block,
        "
def b_init(c): c.x[0] = 1
def b_rhs(c):
  c.dx[0] = c.x[1]
  c.dx[1] = c.u[0] - c.p[0] * c.x[0]
def b_outputs(c): c.y[0] = c.x[0]
",
    );
    let own = json!({"name": "s", "type": "p.b"});
    let typed = json!({"name": "s", "type": "eq.equations", "equations": [
        "input push [m/s^2]", "param k [1/s^2] = 4", "state x [m] = 1", "state v [m/s] = 0",
        "dx/dt = v", "dv/dt = push - k*x"]});
    for method in ["rk4", "trbdf2", "dopri5"] {
        let end = |spring: &Value| {
            let mut m = json!({"format": 1, "plugins": {"p": "p"}, "run": {"dt": 0.01, "t_end": 2},
                "blocks": [spring, {"name": "pull", "type": "eq.equations", "equations": [
                    "input x [m]", "param g [1/s^2] = 5", "a = -g*x"]}],
                "connections": [{"from": "pull.a", "to": "s.push"}, {"from": "s.x", "to": "pull.x"}]});
            m["blocks"][0]["method"] = json!({"name": method});
            last(beside(&p), &m, "s.x").unwrap()
        };
        let got = end(&own);
        assert_eq!(got, end(&typed), "{method}");
        // x'' = -9 x.
        assert!(
            (f64::from_bits(got) - 6.0f64.cos()).abs() < 1e-4,
            "{method}"
        );
    }
}

#[test]
fn formulas_follow_their_inputs_and_the_time() {
    let block = json!({"summary": "A formula.", "outputs": [{"name": "y"}], "exactness": "here",
        "params": [{"name": "a", "default": 2, "range": [0, 9]}]});
    let p = package("formula", block, "def b_outputs(c): c.y[0] = c.p[0] * c.t");
    let y = f64::from_bits(last(beside(&p), &model(), "it.y").unwrap());
    assert!((y - 2.0).abs() < 1e-12, "{y}");
    // Without the libraries that are installed, numpy among them.
    let path = p.join("plugin.json");
    let text = std::fs::read_to_string(&path).unwrap();
    let plain = text.replace("[\"b.py\"]", "[\"-S\",\"b.py\"]");
    assert_ne!(plain, text);
    std::fs::write(&path, plain).unwrap();
    assert_eq!(last(beside(&p), &model(), "it.y").unwrap(), y.to_bits());
}

/// The helper's draws are the kernel's, as the C header's are.
#[test]
fn the_draws_are_the_kernels() {
    use simsandbox_core::random;
    let p = stepping(
        "draws",
        "def b_step(c): c.x[0] = c.unit(3, 1) + c.below(5, 2, 1000)",
    );
    let y = f64::from_bits(last(beside(&p), &model(), "it.y").unwrap());
    // The last of ten steps, numbered from 0.
    let stream = random::stream(1, "it");
    let draw = |id| random::Draws::new(stream, 9, id);
    assert_eq!(y, draw(3).unit(1) + draw(5).below(2, 1000) as f64);
}

#[test]
fn what_goes_wrong_is_said() {
    for (name, step, said) in [
        ("fails", "def b_step(c): c.fail('too cold')", "it: too cold"),
        (
            "raises",
            "def b_step(c): c.x[0] = [][1]",
            "IndexError: list index out of range (b.py line 5)",
        ),
        (
            "ends",
            "def b_step(c):\n  import os\n  print('mesh is bad')\n  os._exit(3)",
            "mesh is bad",
        ),
        (
            "ends-too",
            "def b_step(c):\n  import os\n  os._exit(3)",
            "b_step: ended by itself (exit",
        ),
        (
            "short",
            "def b_step(c): c.x = [1, 2]",
            "its x has 2 numbers, not 1",
        ),
        ("stepless", "", "the program has no function 'b_step'"),
        (
            "no-start",
            "raise SystemExit('no mesh file')",
            "no mesh file",
        ),
    ] {
        let e = run_error(&stepping(name, step));
        assert!(e.contains(said), "{name}: {e}");
    }
    // Not the helper's answer: numbers too few, and no answer at all.
    let p = stepping("garbled", "def b_step(c): pass");
    let code = "import sys, json
i, o = sys.stdin.buffer, sys.stdout.buffer
i.readline()
o.write(b'hello\\n{\"simsandbox\": 1, \"functions\": [\"init\", \"step\", \"outputs\"]}\\n')
o.flush()
i.read(16)
o.write(bytes(8) + (16).to_bytes(8, 'little') + bytes(16)); o.flush()
i.read()
";
    std::fs::write(p.join("b.py"), code).unwrap();
    let e = run_error(&p);
    assert!(e.contains("gave 2 numbers where 1 are due"), "{e}");
    std::fs::write(
        p.join("b.py"),
        code.replace("bytes(8) + (16)", "b'solved! ' + (16)"),
    )
    .unwrap();
    let e = run_error(&p);
    assert!(e.contains("answered what is no answer"), "{e}");
    std::fs::write(
        p.join("b.py"),
        code.replace("\"simsandbox\": 1", "\"simsandbox\": 9"),
    )
    .unwrap();
    let e = run_error(&p);
    assert!(e.contains("speaks exchange 9, not 1"), "{e}");
}

/// What a program prints does not reach the exchange.
#[test]
fn a_program_may_print() {
    let p = stepping(
        "prints",
        "print('made the mesh')
def b_step(c):
  import os
  print('step', c.step); os.write(1, b'from a library\\n'); c.x[0] += 1",
    );
    assert_eq!(last(beside(&p), &model(), "it.y").unwrap(), 10f64.to_bits());
}

/// One that hangs is ended, with what it started, and only its run fails.
#[test]
fn one_that_hangs_is_ended() {
    let p = stepping(
        "hangs",
        "
def b_step(c):
  import subprocess, sys
  child = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)'])
  open(MARK, 'w').write(str(child.pid))
  child.wait()",
    );
    let mark = beside(&p).join("child");
    let code = std::fs::read_to_string(p.join("b.py")).unwrap();
    let named = format!("MARK = {:?}\n{code}", mark.display().to_string());
    std::fs::write(p.join("b.py"), named).unwrap();
    limits::cap_this_thread(1.0);
    let e = run_error(&p);
    limits::cap_this_thread(0.0);
    assert!(
        e.contains("b_step: took longer than 1 s and was stopped"),
        "{e}"
    );
    let child = std::fs::read_to_string(&mark).unwrap();
    if cfg!(target_os = "linux") {
        // Ended: gone, or waiting for its parent to take note.
        let gone = (0..50).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            std::fs::read_to_string(format!("/proc/{child}/stat"))
                .map_or(true, |s| s.contains(") Z "))
        });
        assert!(gone, "{child} still runs");
    }
    // What its manifest asks for holds where the user does not say.
    let path = p.join("plugin.json");
    let m = std::fs::read_to_string(&path).unwrap();
    let m = m.replace("\"needs\"", "\"seconds_per_call\":0.5,\"needs\"");
    std::fs::write(&path, m).unwrap();
    let e = run_error(&p);
    assert!(e.contains("took longer than 0.5 s"), "{e}");
}

const COUNTS: &str = "
n = 0
def b_step(c):
  global n
  n += 1
  c.x[0] = n";

#[test]
fn one_that_remembers_is_found_by_its_test() {
    let p = stepping("remembers", COUNTS);
    let r = computing(&p, || simsandbox_session::plugins::test(&p, &registry()));
    let e = r["blocks"]["b"]["errors"][0]["message"].as_str().unwrap();
    assert!(e.contains("step 2 repeated in a fresh copy"), "{e}");
    assert!(e.contains("make it a state, or say"), "{e}");
}

/// Opening and checking a model starts nothing, allowed or not, and says
/// what cannot run (ADR 0126 points 2 and 3).
#[test]
fn to_look_at_a_model_starts_nothing() {
    let p = stepping("looked-at", "def b_step(c): c.x[0] += 1");
    let mark = beside(&p).join("started");
    let _ = std::fs::remove_file(&mark);
    let code = std::fs::read_to_string(p.join("b.py")).unwrap();
    let marks = format!("open({:?}, 'w')\n{code}", mark.display().to_string());
    std::fs::write(p.join("b.py"), marks).unwrap();
    // Its output feeds another block, whose loop cannot be solved without.
    let mut m = model();
    m["blocks"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "two", "type": "eq.equations",
        "equations": ["input y", "z = 2 * y"]}));
    m["connections"] = json!([{"from": "it.y", "to": "two.y"}]);
    let m = m.to_string();
    let r = computing(beside(&p), || check(&m, &registry()));
    assert_eq!(
        (&r["ok"], &r["unavailable"]),
        (&json!(true), &Value::Null),
        "{r}"
    );
    assert_eq!(r["labels"]["exactness"], "ExactHere");
    let r = refused(beside(&p), || check(&m, &registry()));
    assert_eq!(
        (&r["ok"], &r["warnings"]),
        (&json!(true), &json!([])),
        "{r}"
    );
    let u = &r["unavailable"][0];
    assert_eq!(u["blocks"], json!(["it"]));
    let said = u["message"].as_str().unwrap();
    assert!(
        said.contains("looked-at 1 is not allowed to run here"),
        "{said}"
    );
    assert!(said.contains("simsandbox plugin allow "), "{said}");
    let e = refused(beside(&p), || run(&m, &registry(), None, None).map(drop)).unwrap_err();
    assert!(e.contains("is not allowed to run here"), "{e}");
    // As the app opens it: there, but it does not step.
    let mut s =
        reading::in_folder(Some(beside(&p)), || Session::load("m", &m, &registry())).unwrap();
    assert_eq!(s.labels().unwrap().exactness, Exactness::ExactHere);
    assert!(s.run_until(1.0).is_err());
    assert!(!mark.exists(), "the program was started");
    last(beside(&p), &model(), "it.y").unwrap();
    assert!(mark.exists());
    // A program that is not there.
    let path = p.join("plugin.json");
    let text = std::fs::read_to_string(&path).unwrap();
    let text = text
        .replace("python3", "no-such-solver")
        .replace("\"Python\"", "\"Solver 7\"");
    std::fs::write(&path, text).unwrap();
    let r = computing(beside(&p), || check(&m, &registry()));
    assert_eq!(r["ok"], true, "{r}");
    let said = r["unavailable"][0]["message"].as_str().unwrap();
    assert!(
        said.contains("needs Solver 7: 'no-such-solver' is not found"),
        "{said}"
    );
}

#[test]
fn a_run_rewound_or_repeated_gives_the_same_bits() {
    let folder = examples();
    let text = std::fs::read_to_string(folder.join("rod.ssbx.json")).unwrap();
    let mut m: Value = serde_json::from_str(&text).unwrap();
    m["controls"] = json!({"recorder": {}});
    let mut s = computing(&folder, || Session::load("m", &m.to_string(), &registry())).unwrap();
    let end = |s: &Session| {
        let h = s.signals();
        h.value(h.resolve("rod.middle").unwrap(), h.len() - 1)
            .to_bits()
    };
    s.run_until(40.0).unwrap();
    let first = end(&s);
    s.rewind_to(10.0);
    s.run_until(40.0).unwrap();
    assert_eq!(end(&s), first);
    s.restart().unwrap();
    s.run_until(40.0).unwrap();
    assert_eq!(end(&s), first);
}

/// A study runs the program once it computes, and only then.
#[test]
fn a_study_varies_a_programs_block() {
    let folder = examples();
    let one = |alpha: f64| {
        json!({"format": 1, "plugins": {"rod": "rod"}, "run": {"dt": 0.5, "t_end": 10},
            "blocks": [{"name": "rod", "type": "rod.rod", "params": {"alpha": alpha}}]})
    };
    let study = json!({"format": 1, "plugins": {"rod": "rod"}, "models": {"rod": one(1e-4)},
        "run": {"dt": 0.01, "t_end": 1}, "blocks": [{"name": "sweep", "type": "study",
            "model": "rod", "sample": {"design": "grid",
                "params": [{"param": "rod.alpha", "range": [1e-4, 5e-4], "points": 2}],
                "reduce": {"x": "final(rod.middle)"}}}]});
    let r = refused(&folder, || check(&study.to_string(), &registry()));
    assert_eq!(r["ok"], true, "{r}");
    assert!(r["unavailable"].is_array(), "{r}");
    assert_eq!(r["labels"]["exactness"], "ExactHere");
    let r = computing(&folder, || run(&study.to_string(), &registry(), None, None)).unwrap();
    let got = r.outputs.iter().find(|o| o.name == "sweep.x").unwrap();
    let end = |a| f64::from_bits(last(&folder, &one(a), "rod.middle").unwrap());
    assert_eq!(got.values[..2], [end(1e-4), end(5e-4)]);
}

/// What a package holds is in a model's hash, whatever its program.
#[test]
fn the_hash_follows_every_file_and_not_the_words() {
    let p = stepping("hashed", "def b_step(c): pass");
    let _ = std::fs::remove_file(p.join("mesh.txt"));
    let hash =
        || reading::in_folder(Some(beside(&p)), || model_hash(&model().to_string())).unwrap();
    let first = hash();
    let path = p.join("plugin.json");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replace("Steps itself.", "Steps by itself.")).unwrap();
    assert_eq!(hash(), first);
    std::fs::write(p.join("mesh.txt"), "1 2 3").unwrap();
    assert_ne!(hash(), first);
}

#[test]
fn a_manifests_mistakes_are_told() {
    let p = stepping("mistakes", "def b_step(c): pass");
    let path = p.join("plugin.json");
    let good: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    type Change<'a> = &'a dyn Fn(&mut Value);
    let cases: [(Change, &str); 8] = [
        (
            &|m| {
                drop(
                    m["blocks"]["b"]
                        .as_object_mut()
                        .unwrap()
                        .remove("exactness"),
                )
            },
            "blocks.b.exactness",
        ),
        (
            &|m| m["blocks"]["b"]["memory"] = json!("kept"),
            "`saved` or `replayed`",
        ),
        (
            &|m| {
                m["blocks"]["b"]["memory"] = json!("replayed");
                m["blocks"]["b"]["states"] = json!([]);
                m["blocks"]["b"].as_object_mut().unwrap().remove("method");
            },
            "blocks.b.memory",
        ),
        (
            &|m| m["code"]["wasm"] = json!("b.wasm"),
            "either `wasm` or `process`",
        ),
        (
            &|m| m["code"]["process"]["program"] = json!("/usr/bin/env"),
            "code.process.program",
        ),
        (
            &|m| m["code"]["process"]["needs"] = json!(" "),
            "code.process.needs",
        ),
        (
            &|m| m["code"]["process"]["seconds_per_call"] = json!(0),
            "code.process.seconds_per_call",
        ),
        (
            &|m| m["views"] = json!({"v": {"summary": "s", "slots": [{"name": "x"}]}}),
            "views",
        ),
    ];
    for (change, said) in cases {
        let mut m = good.clone();
        change(&mut m);
        std::fs::write(&path, m.to_string()).unwrap();
        let r = computing(beside(&p), || check(&model().to_string(), &registry()));
        let e = r["errors"][0]["message"]
            .as_str()
            .unwrap_or_else(|| panic!("{said}: {r}"));
        assert!(e.contains(said), "{said}: {e}");
    }
}
