//! Plugins in C and C++ built as programs of the machine (ADR 0126 step 4):
//! the `main` of `simsandbox_plugin.h`. They need a C and a C++ compiler.

use serde_json::{json, Value};
use simsandbox_core::reading::{self, Context};
use simsandbox_plugins::{template, C_HEADER};
use simsandbox_session::examples::registry;
use simsandbox_session::run::run;
use simsandbox_session::Session;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The first of these compilers there is; else the test is passed over,
/// but not in CI, where each system has one.
fn compiler(names: &[&'static str]) -> Option<&'static str> {
    let there = |n: &&&str| Command::new(n).arg("--version").output().is_ok();
    let found = names.iter().find(there).copied();
    if found.is_none() {
        assert!(std::env::var_os("CI").is_none(), "none of {names:?}");
        eprintln!("none of {names:?} is here: not tested");
    }
    found
}

/// Build `source` as `program` in `folder`, strictly.
fn build(folder: &Path, compiler: &str, standard: &str, source: &str, program: &str) {
    let done = Command::new(compiler)
        .current_dir(folder)
        .args(["-O2", "-Wall", "-Wextra", "-Werror", standard, source, "-o"])
        .arg(format!("{program}{}", std::env::consts::EXE_SUFFIX))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{said}");
}

fn computing<T>(package: &Path, f: impl FnOnce() -> T) -> T {
    let around = package.parent().unwrap();
    let context = Context::open(Some(around), &[]).with_programs(true, &[package.into()]);
    reading::with(context, f)
}

fn tested(package: &Path) -> Value {
    computing(package, || {
        simsandbox_session::plugins::test(package, &registry())
    })
}

fn process() -> Value {
    json!({"contract": 1, "process": {"program": "./code", "needs": "a C compiler, to build it"}})
}

/// The source `plugin new` writes, made for WebAssembly, is a program with
/// one line more, its view left as it is.
#[test]
fn one_source_builds_either_way() {
    let Some(cc) = compiler(&["cc", "gcc", "clang"]) else {
        return;
    };
    let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join("native-template");
    let _ = std::fs::remove_dir_all(&p);
    template::create(&p, template::Language::C).unwrap();
    let source = std::fs::read_to_string(p.join("cooling.c")).unwrap();
    let main = "\nSIMSANDBOX_MAIN(SIMSANDBOX_EQUATIONS(cooling))\n";
    std::fs::write(p.join("cooling.c"), source + main).unwrap();
    let mut m: Value =
        serde_json::from_str(&std::fs::read_to_string(p.join("plugin.json")).unwrap()).unwrap();
    m["code"] = process();
    m["blocks"]["cooling"]["exactness"] = json!("here");
    m.as_object_mut().unwrap().remove("views");
    std::fs::write(p.join("plugin.json"), m.to_string()).unwrap();
    let model = p.join("tests/cooling.ssbx.json");
    let mut t: Value = serde_json::from_str(&std::fs::read_to_string(&model).unwrap()).unwrap();
    t.as_object_mut().unwrap().remove("controls");
    std::fs::write(&model, t.to_string()).unwrap();

    let r = tested(&p).to_string();
    assert!(
        r.contains("needs a C compiler, to build it: code is not in its folder"),
        "{r}"
    );
    build(&p, cc, "-std=c99", "cooling.c", "code");
    let r = tested(&p);
    assert_eq!(
        (&r["ok"], &r["warnings"]),
        (&json!(true), &json!([])),
        "{r}"
    );
}

const CODE: &str = r#"
#include <cstdio>
#include <cstdlib>
#include <vector>
#include "simsandbox_plugin.h"

/* Steps itself, and prints: none of it reaches SimSandbox's pipe. */
SIMSANDBOX_BLOCK(draws)
void draws_init(const call *c) { c->x[0] = c->p[0]; }
void draws_step(const call *c) {
  std::printf("step %d at %g\n", (int)c->step, c->t);
  if (c->t > 0.75 && c->p[1] > 0) { simsandbox_fail(c, "it is \"too\" late"); return; }
  if (c->t > 0.75 && c->p[1] < 0) std::abort();
  c->x[0] += simsandbox_unit(c, 3, 1) + c->u[0] * c->dt;
}
void draws_outputs(const call *c) { c->y[0] = c->x[0]; c->y[1] = c->t; }

/* Keeps its whole past. */
static std::vector<double> past;
SIMSANDBOX_BLOCK(keeps)
void keeps_init(const call *c) { past.assign(1, 1.0); c->x[0] = 0; }
void keeps_step(const call *c) {
  double sum = 0;
  for (double v : past) sum = 0.9 * sum + v;
  past.push_back(sum / (1 + sum));
  c->x[0] = c->t + c->dt;
}
void keeps_outputs(const call *c) { c->y[0] = past.back() + (double)past.size(); }
void keeps_save(const call *c) {
  simsandbox_u64 n = past.size();
  simsandbox_keep(c, &n, sizeof n);
  simsandbox_keep(c, past.data(), n * sizeof(double));
}
void keeps_restore(const call *c) {
  simsandbox_u64 n = 0;
  simsandbox_take(c, &n, sizeof n);
  past.resize(n);
  simsandbox_take(c, past.data(), TAKEN * sizeof(double));
}

SIMSANDBOX_BLOCK(twice)
void twice_outputs(const call *c) { c->y[0] = 2 * c->u[0]; }

SIMSANDBOX_MAIN(SIMSANDBOX_STEPS(draws), SIMSANDBOX_SAVED(keeps), SIMSANDBOX_FORMULA(twice))
"#;

/// A package in C++ with a block of each other kind; `taken` is how many
/// numbers one of them takes back.
fn kinds(name: &str, taken: &str) -> Option<PathBuf> {
    let cxx = compiler(&["c++", "g++", "clang++"])?;
    let p = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("plugin-native")
        .join(name)
        .join("p");
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("simsandbox_plugin.h"), C_HEADER).unwrap();
    std::fs::write(p.join("code.cpp"), CODE.replace("TAKEN", taken)).unwrap();
    let method = json!({"name": "own", "speed": "realtime", "accuracy": "qualitative"});
    let m = json!({"format": 1, "name": name, "version": "1", "summary": "Made for a test.",
        "license": "MIT", "code": process(), "blocks": {
            "draws": {"summary": "Random steps.", "inputs": [{"name": "u"}],
                "outputs": [{"name": "y"}, {"name": "t", "unit": "s"}], "states": ["x"],
                "params": [{"name": "x0", "default": 1, "range": [0, 2], "role": "start"},
                           {"name": "fails", "default": 0, "range": [-1, 1]}],
                "exactness": "here", "method": method},
            "keeps": {"summary": "Keeps its past.", "outputs": [{"name": "y"}],
                "states": ["clock"], "memory": "saved", "exactness": "here", "method": method},
            "twice": {"summary": "Twice.", "inputs": [{"name": "u"}],
                "outputs": [{"name": "y", "reads": ["u"]}], "reads_time": false,
                "exactness": "here"}}});
    std::fs::write(p.join("plugin.json"), m.to_string()).unwrap();
    build(&p, cxx, "-std=c++11", "code.cpp", "code");
    Some(p)
}

fn model() -> Value {
    json!({"format": 1, "plugins": {"p": "p"}, "run": {"dt": 0.1, "t_end": 2},
        "blocks": [{"name": "k", "type": "p.keeps"}, {"name": "two", "type": "p.twice"},
                   {"name": "d", "type": "p.draws"}],
        "connections": [{"from": "k.y", "to": "two.u"}, {"from": "two.y", "to": "d.u"}]})
}

/// The last values of `k.y`, `two.y`, `d.y` and `d.t`.
fn ends(p: &Path, v: &Value) -> Result<Vec<f64>, String> {
    let r = computing(p, || run(&v.to_string(), &registry(), None, None))?;
    let of = |n: &str| r.outputs.iter().find(|o| o.name == n).unwrap();
    let ends = ["k.y", "two.y", "d.y", "d.t"].map(|n| *of(n).values.last().unwrap());
    Ok(ends.into())
}

#[test]
fn each_kind_runs_draws_fails_and_goes_back() {
    let Some(p) = kinds("kinds", "n") else { return };
    let r = tested(&p);
    assert_eq!(r["ok"], true, "{r}");

    // Against the same rules worked out here.
    let (mut past, mut d, dt) = (vec![1.0], 1.0, 0.1);
    let mut y = |k: usize| {
        for _ in past.len()..=k {
            let sum = past.iter().fold(0.0, |s, v| 0.9 * s + v);
            past.push(sum / (1.0 + sum));
        }
        past[k] + (k + 1) as f64
    };
    let without = {
        let mut v = model();
        v["connections"][1] = json!({"from": "zero.y", "to": "d.u"});
        v["blocks"][1] = json!({"name": "zero", "type": "input.value", "params": {"y": 0}});
        v["connections"].as_array_mut().unwrap().remove(0);
        let r = computing(&p, || run(&v.to_string(), &registry(), None, None)).unwrap();
        let o = r.outputs.iter().find(|o| o.name == "d.y").unwrap();
        *o.values.last().unwrap()
    };
    let end = ends(&p, &model()).unwrap();
    assert!((end[0] - y(20)).abs() < 1e-12, "{end:?}");
    assert_eq!(end[1], 2.0 * end[0]);
    for k in 0..20 {
        d += 2.0 * y(k) * dt;
    }
    // Its draws are the same whatever it is given.
    assert!((end[2] - d - (without - 1.0)).abs() < 1e-9, "{end:?} {d}");
    assert!(
        (end[3] - 2.0).abs() < 1e-12,
        "the outputs are at the step's end"
    );

    // Taken back and on, to the same bits.
    computing(&p, || {
        let mut v = model();
        v["controls"] = json!({"recorder": {"every": 3}});
        let mut s = Session::load("m", &v.to_string(), &registry()).unwrap();
        s.run_until(2.0).unwrap();
        let first = (s.outputs_of("k"), s.outputs_of("d"));
        s.rewind_to(0.7);
        s.run_until(2.0).unwrap();
        assert_eq!((s.outputs_of("k"), s.outputs_of("d")), first);
    });

    let failing = |how: i32| {
        let mut v = model();
        v["blocks"][2]["params"] = json!({"fails": how});
        ends(&p, &v).unwrap_err()
    };
    let e = failing(1);
    assert!(e.contains("it is \"too\" late"), "{e}");
    // What it printed is there though it ended without a word.
    let e = failing(-1);
    assert!(e.contains("step 8 at 0.8"), "{e}");
}

#[test]
fn what_is_not_taken_back_is_said() {
    let Some(p) = kinds("forgets", "(n - 1)") else {
        return;
    };
    let r = tested(&p).to_string();
    assert!(r.contains("it takes back less than it kept"), "{r}");
}
