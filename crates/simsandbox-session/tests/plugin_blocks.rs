//! Plugins' blocks in WebAssembly (ADR 0123 step 2): the example packages
//! of `examples/plugins`, and packages written badly on purpose.

use serde_json::{json, Value};
use simsandbox_core::block::{AccuracyClass, Block, StepIo};
use simsandbox_core::random;
use simsandbox_core::reading::{self, Context};
use simsandbox_core::registry::{BlockConfig, Registry};
use simsandbox_file::ModelFile;
use simsandbox_plugins::limits;
use simsandbox_session::describe::check;
use simsandbox_session::diagram::{apply_in, Diagram, Edit, Scope};
use simsandbox_session::examples::registry;
use simsandbox_session::run::{model_hash, run};
use simsandbox_session::Session;
use std::path::{Path, PathBuf};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins")
}

fn example(name: &str) -> Value {
    let text = std::fs::read_to_string(examples().join(name)).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// Run `f` as for a model saved in `folder`.
fn within<T>(folder: &Path, f: impl FnOnce() -> T) -> T {
    reading::with(Context::open(Some(folder), &[]), f)
}

fn outputs(folder: &Path, v: &Value) -> Vec<(String, Vec<u64>)> {
    let r = within(folder, || run(&v.to_string(), &registry(), None, None)).unwrap();
    r.outputs
        .into_iter()
        .map(|o| (o.name, o.values.iter().map(|x| x.to_bits()).collect()))
        .collect()
}

fn of(outputs: &[(String, Vec<u64>)], name: &str) -> Vec<u64> {
    let found = outputs.iter().find(|o| o.0 == name);
    found.unwrap_or_else(|| panic!("no {name}")).1.clone()
}

/// The registry with the package in `folder` as `p`.
fn with_package(folder: &Path) -> Registry {
    let mut r = registry();
    r.add_plugin("p", folder).unwrap();
    r
}

fn outputs_at(b: &dyn Block, t: f64, p: &[f64]) -> Result<Vec<f64>, String> {
    let mut y = vec![0.0; b.spec().output_len()];
    let io = StepIo {
        params: p,
        inputs: &[],
        state: &mut [],
        outputs: &mut y,
        tables: &mut [],
        population_inputs: &[],
        population_outputs: &mut [],
    };
    b.compute_outputs(t, io).map_err(|e| e.to_string())?;
    Ok(y)
}

/// Existing code, unchanged, gives the results published with it: every
/// verification satellite, to the digits printed.
#[test]
fn sgp4_gives_its_published_results() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("sgp4-verification.json")).unwrap();
    let folder = examples().join("satellite");
    let b = within(&folder, || {
        with_package(&folder).build("p.sgp4", "s", &BlockConfig::default())
    })
    .unwrap();
    let (mut worst, mut rows) = ([0.0f64; 2], 0);
    for c in &cases {
        let p: Vec<f64> = serde_json::from_value(c["params"].clone()).unwrap();
        // Its elements are impossible: the code says so, and the published
        // file repeats the line before.
        if c["satellite"] == 33334 {
            let e = outputs_at(&*b, 0.0, &p).unwrap_err();
            assert!(e.contains("s: SGP4: the eccentricity"), "{e}");
            continue;
        }
        for row in c["rows"].as_array().unwrap() {
            let row: Vec<f64> = serde_json::from_value(row.clone()).unwrap();
            let y = outputs_at(&*b, row[0] * 60.0, &p).unwrap();
            for k in 0..6 {
                let d = (y[k] - row[k + 1]).abs();
                assert!(d.is_finite(), "{} at {}", c["satellite"], row[0]);
                worst[k / 3] = worst[k / 3].max(d);
            }
            rows += 1;
        }
    }
    assert!(
        rows > 150 && worst[0] < 1e-6 && worst[1] < 1e-8,
        "{worst:?}"
    );
}

/// The same bits on every system: CI runs this on each.
#[test]
fn results_are_the_same_bits_everywhere() {
    let hash = |model: &str, names: &[&str]| {
        let all = outputs(&examples(), &example(model));
        let bytes = names
            .iter()
            .flat_map(|n| of(&all, n))
            .flat_map(u64::to_le_bytes);
        // FNV-1a.
        bytes.fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        })
    };
    assert_eq!(
        [
            hash("spring.ssbx.json", &["spring.x", "controller.push"]),
            hash("satellite.ssbx.json", &["vanguard.r", "vanguard.v"]),
            hash("wander.ssbx.json", &["particle.x", "particle.y"]),
        ],
        [
            1614835487887800651,
            2531887920900869618,
            2358299694093966504
        ]
    );
}

/// A plugin's equations are fused with typed ones: the bits of the same
/// spring written as typed equations. By the stiff methods' own choice the
/// typed spring's derivatives are exact and the plugin's are differences,
/// so there the two agree to what each step is solved to.
#[test]
fn a_plugins_equations_are_solved_with_their_neighbours() {
    let plugin = example("spring.ssbx.json");
    let mut typed = plugin.clone();
    typed["blocks"][0] = json!({"name": "spring", "type": "eq.equations", "equations": [
        "input push [m/s^2]", "param k [1/s^2] = 4", "param c [1/s] = 0.3",
        "state x [m] = 1", "state v [m/s] = 0", "dx/dt = v", "dv/dt = push - k*x - c*v"]});
    let s = within(&examples(), || {
        Session::load("spring", &plugin.to_string(), &registry())
    })
    .unwrap();
    let labels = s.labels().unwrap();
    assert!(labels.held.is_empty(), "no wire is held over the step");
    assert!(labels.stated.is_empty(), "its method is SimSandbox's");
    let both = |method: Value| {
        let with = |mut v: Value| {
            for b in v["blocks"].as_array_mut().unwrap() {
                b["method"] = method.clone();
            }
            outputs(&examples(), &v)
        };
        (with(plugin.clone()), with(typed.clone()))
    };
    for method in [
        json!({"name": "rk4"}),
        json!({"name": "trbdf2", "jacobian": "differences"}),
        json!({"name": "dopri5"}),
    ] {
        let (a, b) = both(method.clone());
        for n in ["spring.x", "controller.push"] {
            assert_eq!(of(&a, n), of(&b, n), "{n} by {method}");
        }
    }
    let (a, b) = both(json!({"name": "trbdf2"}));
    for n in ["spring.x", "controller.push"] {
        let (a, b) = (of(&a, n), of(&b, n));
        assert_eq!(a.len(), b.len());
        for (a, b) in a.into_iter().zip(b) {
            let (a, b) = (f64::from_bits(a), f64::from_bits(b));
            assert!((a - b).abs() < 1e-10, "{n}: {a} vs {b}");
        }
    }
}

/// A plugin draws the kernel's own random numbers.
#[test]
fn a_plugins_random_draws_are_the_kernels() {
    let got = of(
        &outputs(&examples(), &example("wander.ssbx.json")),
        "particle.x",
    );
    let stream = random::stream(1, "particle");
    let spread = (2.0f64 * 1.0 * 0.01).sqrt();
    let mut x = 0.0f64;
    let mut want = vec![x.to_bits()];
    for step in 0..got.len() as u64 - 1 {
        let d = random::Draws::new(stream, step, 0);
        x += spread * (0..12).fold(-6.0, |s, k| s + d.unit(k));
        want.push(x.to_bits());
    }
    assert_eq!(got, want);
}

/// A package `name` of one block, `b`, whose module is `functions` of a
/// WebAssembly text with a memory: the call is `(local.get 0)`, its lists'
/// pointers at 40 (p), 44 (u), 48 (x), 52 (dx) and 56 (y).
fn package(name: &str, block: Value, functions: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("plugin-blocks")
        .join(name);
    std::fs::create_dir_all(&folder).unwrap();
    write_module(&folder, functions);
    let m = json!({"format": 1, "name": name, "version": "1", "summary": "Made for a test.",
        "license": "MIT", "code": {"wasm": "b.wasm", "contract": 1}, "blocks": {"b": block}});
    std::fs::write(folder.join("plugin.json"), m.to_string()).unwrap();
    folder
}

fn write_module(folder: &Path, functions: &str) {
    let text = format!(
        r#"(module (memory (export "memory") 2) (global $kept (mut f64) (f64.const 0))
           (func (export "simsandbox_memory") (param i32) (result i32) (i32.const 65536))
           (data (i32.const 16) "too cold\00") {functions})"#
    );
    std::fs::write(folder.join("b.wasm"), wat::parse_str(text).unwrap()).unwrap();
}

/// A block that steps itself: `step` its step, its output its state.
fn stepping(name: &str, more: Value, step: &str) -> PathBuf {
    let mut block = json!({"summary": "Steps itself.", "outputs": [{"name": "y"}], "states": ["x"],
        "method": {"name": "own", "speed": "realtime", "accuracy": "qualitative"}});
    for (k, v) in more.as_object().unwrap() {
        block[k] = v.clone();
    }
    package(
        name,
        block,
        &format!("{SHOWS} {STARTS} (func (export \"b_step\") (param i32) {step})"),
    )
}

const SHOWS: &str = r#"(func (export "b_outputs") (param i32)
    (f64.store (i32.load offset=56 (local.get 0)) (f64.load (i32.load offset=48 (local.get 0)))))"#;
const STARTS: &str = r#"(func (export "b_init") (param i32))"#;

/// Counts its calls, at an address of its memory, and gives the count.
const COUNTS: &str = "(f64.store (i32.const 0) (f64.add (f64.load (i32.const 0)) (f64.const 1)))
    (f64.store (i32.load offset=48 (local.get 0)) (f64.load (i32.const 0)))";

/// A model of the block of `package`, beside it.
fn model_of(package: &Path) -> Value {
    json!({"format": 1, "plugins": {"p": package.file_name().unwrap().to_str().unwrap()},
           "run": {"dt": 0.1, "t_end": 1}, "blocks": [{"name": "it", "type": "p.b"}]})
}

fn beside(package: &Path) -> &Path {
    package.parent().unwrap()
}

/// The first error `check` gives of the block of `package`.
fn error(package: &Path) -> String {
    let r = within(beside(package), || {
        check(&model_of(package).to_string(), &registry())
    });
    assert_eq!(r["ok"], false, "{r}");
    r["errors"][0]["message"].as_str().unwrap().into()
}

fn run_error(package: &Path) -> String {
    within(beside(package), || {
        run(&model_of(package).to_string(), &registry(), None, None)
    })
    .map(drop)
    .expect_err("it fails")
}

#[test]
fn a_block_that_remembers_is_found() {
    let e = error(&stepping("remembers", json!({}), COUNTS));
    assert!(e.contains("step 2 repeated in a fresh copy"), "{e}");
    let saved = json!({"memory": "saved"});
    let p = stepping("remembers-and-says-so", saved.clone(), COUNTS);
    let r = within(beside(&p), || check(&model_of(&p).to_string(), &registry()));
    assert_eq!(r["ok"], true, "{r}");
    // What a module keeps outside its memory cannot be saved.
    let global = "(global.set $kept (f64.add (global.get $kept) (f64.const 1)))
        (f64.store (i32.load offset=48 (local.get 0)) (global.get $kept))";
    let e = error(&stepping("remembers-elsewhere", saved, global));
    assert!(e.contains("not in its globals"), "{e}");
}

/// ADR 0123 point 5: the memory is saved with each snapshot.
#[test]
fn a_saved_memory_is_rewound_and_started_again() {
    let p = stepping("rewound", json!({"memory": "saved"}), COUNTS);
    let mut m = model_of(&p);
    m["run"]["t_end"] = json!(10);
    m["controls"] = json!({"recorder": {}});
    let mut s = within(beside(&p), || {
        Session::load("m", &m.to_string(), &registry())
    })
    .unwrap();
    let last = |s: &Session| {
        let h = s.signals();
        let y = h.resolve("it.y").unwrap();
        h.value(y, h.len() - 1)
    };
    s.run_until(4.0).unwrap();
    assert_eq!(last(&s), 40.0);
    s.rewind_to(1.0);
    assert_eq!(last(&s), 10.0);
    s.run_until(4.0).unwrap();
    assert_eq!(last(&s), 40.0);
    s.restart().unwrap();
    s.run_until(1.0).unwrap();
    assert_eq!(last(&s), 10.0);
}

#[test]
fn runs_rewound_give_the_same_bits() {
    for (model, signal) in [("spring", "spring.x"), ("wander", "particle.x")] {
        let mut v = example(&format!("{model}.ssbx.json"));
        v["controls"]["recorder"] = json!({});
        let mut s = within(&examples(), || {
            Session::load("s", &v.to_string(), &registry())
        })
        .unwrap();
        let end = |s: &Session| {
            let h = s.signals();
            let x = h.resolve(signal).unwrap();
            h.value(x, h.len() - 1).to_bits()
        };
        s.run_until(4.0).unwrap();
        let first = end(&s);
        s.rewind_to(1.0);
        s.run_until(4.0).unwrap();
        assert_eq!(end(&s), first, "{model}");
    }
}

#[test]
fn a_block_that_hangs_or_crashes_fails_with_a_reason() {
    limits::cap_this_thread(0.5);
    let e = run_error(&stepping("hangs", json!({}), "(loop (br 0))"));
    limits::cap_this_thread(0.0);
    assert!(
        e.contains("it: b_step: stopped: one call took more than 0.5 s"),
        "{e}"
    );
    // From outside, whatever its limit; here, as it stops every call.
    let p = stepping("stopped", json!({}), "(loop (br 0))");
    // The last call is no longer seen running.
    while limits::running().is_some() {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let e = std::thread::scope(|s| {
        let run = s.spawn(|| run_error(&p));
        while limits::running().is_none_or(|t| t < 0.2) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        limits::stop();
        run.join().unwrap()
    });
    assert!(e.ends_with("b_step: stopped"), "by its limit: {e}");
    let e = run_error(&stepping("crashes", json!({}), "unreachable"));
    assert!(e.contains("unreachable"), "{e}");
    let outside = "(f64.store (i32.const 131072) (f64.const 1))";
    let e = run_error(&stepping("outside", json!({}), outside));
    assert!(e.contains("out of bounds"), "{e}");
    // More memory than allowed is not given: the module is told so.
    let greedy = "(if (i32.ne (memory.grow (i32.const 4096)) (i32.const -1)) (then unreachable))";
    let p = stepping("greedy", json!({}), greedy);
    outputs(beside(&p), &model_of(&p));
}

/// Equations cannot fail in the kernel's inner loop: the step says why
/// (ADR 0123 point 8), alone or fused.
#[test]
fn equations_that_fail_give_their_reason() {
    // Fails below 0.5: writes where the reason is, "too cold", to the call.
    let functions = format!(
        r#"{SHOWS} (func (export "b_init") (param i32)
             (f64.store (i32.load offset=48 (local.get 0)) (f64.const 1)))
           (func (export "b_rhs") (param i32)
             (if (f64.lt (f64.load (i32.load offset=48 (local.get 0))) (f64.const 0.5))
               (then (i32.store offset=4 (local.get 0) (i32.const 16))))
             (f64.store (i32.load offset=52 (local.get 0)) (f64.const -1)))"#
    );
    let block = json!({"summary": "Cools.", "outputs": [{"name": "y"}], "states": ["x"]});
    let p = package("cools", block, &functions);
    let alone = model_of(&p);
    let mut fused = alone.clone();
    fused["blocks"].as_array_mut().unwrap().push(
        json!({"name": "reads", "type": "eq.equations", "equations": ["input a", "state z = 0", "dz/dt = a"]}),
    );
    fused["connections"] = json!([{"from": "it.y", "to": "reads.a"}]);
    for (v, method) in [
        (&alone, "rk4"),
        (&fused, "rk4"),
        (&fused, "dopri5"),
        (&fused, "trbdf2"),
    ] {
        let mut v = v.clone();
        for b in v["blocks"].as_array_mut().unwrap() {
            b["method"] = json!({"name": method});
        }
        let e = within(beside(&p), || run(&v.to_string(), &registry(), None, None));
        let e = e.map(drop).expect_err("it fails");
        assert!(e.contains("it: too cold"), "{method}: {e}");
    }
}

#[test]
fn an_input_read_and_not_listed_is_found() {
    let block = |reads: Value| {
        json!({"summary": "Passes on.", "inputs": [{"name": "u"}],
               "outputs": [{"name": "y", "reads": reads}]})
    };
    let passes = r#"(func (export "b_outputs") (param i32)
        (f64.store (i32.load offset=56 (local.get 0)) (f64.load (i32.load offset=44 (local.get 0)))))"#;
    let with = |name: &str, reads: Value| {
        let p = package(name, block(reads), passes);
        let r = simsandbox_session::plugins::test(&p, &registry());
        (r["ok"] == true, r["blocks"]["b"]["errors"].to_string())
    };
    let (ok, errors) = with("reads-quietly", json!([]));
    assert!(
        !ok && errors.contains("output y changes at once with its input u"),
        "{errors}"
    );
    assert_eq!(with("reads-openly", json!(["u"])), (true, "[]".into()));
}

/// Inputs are not known as a run starts: an init that uses one is told so,
/// where it would have started from 0 (the trial of the authors' guide).
#[test]
fn an_init_that_uses_an_input_is_found() {
    let tested = |p: &Path| {
        let r = simsandbox_session::plugins::test(p, &registry());
        r["blocks"]["b"]["errors"][0]["message"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let takes = |to: &str| {
        format!(
            r#"{SHOWS} (func (export "b_init") (param i32)
               (f64.store {to} (f64.load (i32.load offset=44 (local.get 0)))))"#
        )
    };
    let state = "(i32.load offset=48 (local.get 0))";
    let input = json!({"inputs": [{"name": "u"}]});
    let p = stepping("starts-from-input", input.clone(), "");
    write_module(
        &p,
        &format!(r#"{} (func (export "b_step") (param i32))"#, takes(state)),
    );
    let e = tested(&p);
    assert!(e.contains("inputs are not known yet in init"), "{e}");
    // Kept in its memory, it shows once a step uses it.
    let mut saved = input;
    saved["memory"] = json!("saved");
    let p = stepping("remembers-input", saved, "");
    write_module(
        &p,
        &format!(
            r#"{} (func (export "b_step") (param i32)
               (f64.store {state} (f64.load (i32.const 0))))"#,
            takes("(i32.const 0)")
        ),
    );
    let e = tested(&p);
    assert!(
        e.contains("step 1 gives NaN") && e.contains("\"role\": \"start\""),
        "{e}"
    );
    // Only a program is given its calls again.
    let p = stepping("replayed-module", json!({"memory": "replayed"}), COUNTS);
    let m = simsandbox_file::packages::Manifest::of(".", Some(&p));
    let e = m.unwrap_err();
    assert!(
        e.contains("blocks.b.memory: only a block that runs in a program"),
        "{e}"
    );
}

/// `plugin test` passes on what `check` warns of in a test's model: a view
/// that is not there leaves the run as it was.
#[test]
fn a_test_models_warnings_are_passed_on() {
    let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join("warned-plugin");
    let _ = std::fs::remove_dir_all(&p);
    use simsandbox_plugins::template::{create, Language};
    create(&p, Language::C).unwrap();
    let model = p.join("tests/cooling.ssbx.json");
    let text = std::fs::read_to_string(&model).unwrap();
    std::fs::write(&model, text.replace("own.thermometer", "own.nope")).unwrap();
    let r = simsandbox_session::plugins::test(&p, &registry());
    assert_eq!(r["ok"], true);
    let w = r["warnings"][0].as_str().unwrap();
    assert!(
        w.starts_with("tests/cooling.ssbx.json: ") && w.contains("own.nope"),
        "{w}"
    );
}

/// A module may have what a C library brings: a start of its own, which
/// runs, and printing, which goes nowhere (its writes are all taken).
/// Ending the program fails the call; a clock is refused.
#[test]
fn what_a_c_library_asks_for_is_answered() {
    let p = stepping("library", json!({}), "");
    let of = |import: &str, body: &str| {
        let text = format!(
            r#"(module {import} (memory (export "memory") 2) (global $set (mut f64) (f64.const 0))
               (func (export "_initialize") (global.set $set (f64.const 7)))
               (func (export "simsandbox_memory") (param i32) (result i32) (i32.const 65536))
               (func (export "b_init") (param i32))
               (func (export "b_step") (param i32))
               (func (export "b_outputs") (param $c i32) {body}))"#
        );
        std::fs::write(p.join("b.wasm"), wat::parse_str(text).unwrap()).unwrap();
    };
    let last = || {
        let out = within(beside(&p), || outputs(beside(&p), &model_of(&p)));
        f64::from_bits(*of_last(&out))
    };
    let give = |v: &str| format!("(f64.store (i32.load offset=56 (local.get $c)) {v})");
    of("", &give("(global.get $set)"));
    assert_eq!(last(), 7.0);
    // Two pieces, of 5 and 6 bytes, listed at 128: written, 11 in all.
    let write = r#"(import "wasi_snapshot_preview1" "fd_write"
        (func $write (param i32 i32 i32 i32) (result i32)))"#;
    let print = format!(
        "(i32.store (i32.const 132) (i32.const 5)) (i32.store (i32.const 140) (i32.const 6))
         (drop (call $write (i32.const 1) (i32.const 128) (i32.const 2) (i32.const 160))) {}",
        give("(f64.convert_i32_u (i32.load (i32.const 160)))")
    );
    of(write, &print);
    assert_eq!(last(), 11.0);
    let exit = r#"(import "wasi_snapshot_preview1" "proc_exit" (func $exit (param i32)))"#;
    of(exit, "(call $exit (i32.const 3))");
    assert!(run_error(&p).contains("it ended the program: exit(3)"));
    let clock = r#"(import "wasi_snapshot_preview1" "clock_time_get"
        (func (param i32 i64 i32) (result i32)))"#;
    of(clock, "");
    let e = error(&p);
    assert!(e.contains("asks for 'clock_time_get'"), "{e}");
    let report = within(beside(&p), || check(&model_of(&p).to_string(), &registry()));
    assert_eq!(report["errors"][0]["path"], "blocks[0].type", "{report}");
}

/// The last value of the only output.
fn of_last(outputs: &[(String, Vec<u64>)]) -> &u64 {
    outputs[0].1.last().unwrap()
}

/// A new plugin (ADR 0123, its order's step 4) works as it is, in both
/// languages, and says how it is built.
#[test]
fn a_new_plugin_works_as_it_is() {
    use simsandbox_plugins::template::{create, Language};
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("new-plugins");
    let _ = std::fs::remove_dir_all(&root);
    for (name, code) in [("c", "cooling.c"), ("rust", "cooling.rs")] {
        let l = Language::named(name).unwrap();
        let p = root.join(format!("my \"own\" {name}").replace('"', "'"));
        let files = create(&p, l).unwrap();
        assert!(files.contains(&code) && files.iter().all(|f| p.join(f).is_file()));
        let r = simsandbox_session::plugins::test(&p, &registry());
        assert_eq!(
            (&r["ok"], &r["warnings"]),
            (&json!(true), &json!([])),
            "{r}"
        );
        assert_eq!(r["package"], format!("my 'own' {name}"));
        let readme = std::fs::read_to_string(p.join("README.md")).unwrap();
        assert!(readme.contains(l.build()) && readme.contains(code));
        assert!(!readme.contains("NAME") && !readme.contains("FOLDER"));
        let guide = include_str!("../../../docs/guides/writing-plugins.md");
        let mut builds = vec![l.build().to_string()];
        builds.extend(l.build_with_zig());
        for b in builds {
            assert!(guide.contains(&b), "the guide builds it otherwise: {b}");
        }
        let model = std::fs::read_to_string(p.join("tests/cooling.ssbx.json")).unwrap();
        let (_, session) = within(&p.join("tests"), || {
            let c = simsandbox_session::describe::check(&model, &registry());
            assert_eq!(
                (&c["ok"], &c["warnings"]),
                (&json!(true), &json!([])),
                "{c}"
            );
            (c, Session::load("m", &model, &registry()).unwrap())
        });
        assert!(!session.timeless());
        assert!(create(&p, l).unwrap_err().contains("not an empty folder"));
    }
    assert!(Language::named("fortran").is_none());
}

/// A formula's code does not show whether it reads the time: it is taken
/// to, unless its manifest says not, which is checked (ADR 0124).
#[test]
fn a_formula_runs_in_time_unless_it_says_not() {
    let of = |says: Value, body: &str, name: &str| {
        let mut b = json!({"summary": "A formula.", "outputs": [{"name": "y"}]});
        if !says.is_null() {
            b["reads_time"] = says;
        }
        let code = format!(
            r#"(func (export "b_outputs") (param i32)
               (f64.store (i32.load offset=56 (local.get 0)) {body}))"#
        );
        let p = package(name, b, &code);
        let timeless = within(beside(&p), || {
            Session::load("m", &model_of(&p).to_string(), &registry())
        })
        .map(|s| s.timeless());
        let r = simsandbox_session::plugins::test(&p, &registry());
        (timeless, r["blocks"]["b"]["errors"].to_string())
    };
    let time = "(f64.load offset=8 (local.get 0))";
    let two = "(f64.const 2)";
    assert_eq!(of(json!(null), time, "time"), (Ok(false), "[]".into()));
    assert_eq!(of(json!(false), two, "no-time"), (Ok(true), "[]".into()));
    let (_, errors) = of(json!(false), time, "time-denied");
    assert!(errors.contains("change with the time"), "{errors}");
}

/// `quantitative` counts with a test that uses the block (ADR 0123 point
/// 11), and the labels say whose words they are.
#[test]
fn labels_are_earned() {
    let method = json!({"method": {"name": "own", "speed": "batch", "accuracy": "quantitative"}});
    let p = stepping("labelled", method, "");
    let loaded = || {
        within(beside(&p), || {
            Session::load("m", &model_of(&p).to_string(), &registry())
        })
        .unwrap()
    };
    let s = loaded();
    assert_eq!(
        s.labels().unwrap().labels.accuracy,
        AccuracyClass::Qualitative
    );
    assert_eq!(s.labels().unwrap().stated, ["it"]);
    let warned = |s: &Session| {
        s.warnings
            .iter()
            .any(|w| w.contains("counts as qualitative"))
    };
    assert!(warned(&s), "{:?}", s.warnings);
    // A test that uses the block.
    let path = p.join("plugin.json");
    let mut m: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    m["tests"] = json!([{"model": "rests.ssbx.json", "source": "it stays where it is",
        "expect": [{"signal": "it.y", "value": 0, "tolerance": 0}]}]);
    std::fs::write(&path, m.to_string()).unwrap();
    let mut test = model_of(&p);
    test["plugins"]["p"] = json!(".");
    std::fs::write(p.join("rests.ssbx.json"), test.to_string()).unwrap();
    let s = loaded();
    assert_eq!(
        s.labels().unwrap().labels.accuracy,
        AccuracyClass::Quantitative
    );
    assert!(!warned(&s));
    let report = simsandbox_session::plugins::test(&p, &registry());
    assert_eq!(report["ok"], true, "{report}");
}

/// ADR 0123 point 6: what a model uses of a package is in its hash.
#[test]
fn the_hash_follows_the_code_and_not_the_words() {
    let p = stepping(
        "hashed",
        json!({"params": [{"name": "a", "default": 1, "range": [0, 2]}]}),
        "",
    );
    let hash = || {
        let r = within(beside(&p), || model_hash(&model_of(&p).to_string()));
        r.unwrap()
    };
    let path = p.join("plugin.json");
    let text = std::fs::read_to_string(&path).unwrap();
    let first = hash();
    let change = |from: &str, to: &str| {
        assert!(text.contains(from));
        std::fs::write(&path, text.replace(from, to)).unwrap();
        hash()
    };
    assert_eq!(change("Steps itself.", "Steps by itself."), first);
    assert_ne!(change("\"default\":1", "\"default\":1.5"), first);
    std::fs::write(&path, &text).unwrap();
    assert_eq!(hash(), first);
    write_module(
        &p,
        &format!("{SHOWS} {STARTS} (func (export \"b_step\") (param i32) (nop))"),
    );
    assert_ne!(hash(), first);
}

/// Two used models may call different packages by one name.
#[test]
fn used_models_keep_their_own_plugins() {
    let set = |v: &str| format!("(f64.store (i32.load offset=48 (local.get 0)) (f64.const {v}))");
    let one = stepping("one", json!({}), &set("1"));
    let two = stepping("two", json!({}), &set("2"));
    let folder = beside(&one);
    for p in [&one, &two] {
        let mut m = model_of(p);
        m["outputs"] = json!([{"name": "y", "from": "it.y"}]);
        let name = p.file_name().unwrap().to_str().unwrap();
        std::fs::write(folder.join(format!("uses-{name}.ssbx.json")), m.to_string()).unwrap();
    }
    for clock in [json!("shared"), Value::Null] {
        let mut m = json!({"format": 1, "plugins": {"p": "two"}, "run": {"dt": 0.1, "t_end": 1},
            "blocks": [{"name": "a", "file": "uses-one.ssbx.json"},
                       {"name": "b", "file": "uses-two.ssbx.json"},
                       {"name": "c", "type": "p.b"}]});
        if !clock.is_null() {
            for k in 0..2 {
                m["blocks"][k]["clock"] = clock.clone();
            }
        }
        let r = within(folder, || check(&m.to_string(), &registry()));
        assert_eq!(r["ok"], true, "{r}");
        let s = within(folder, || {
            let mut s = Session::load("m", &m.to_string(), &registry())?;
            s.run_until(1.0).map_err(|e| e.to_string())?;
            Ok::<_, String>(s)
        })
        .unwrap();
        let h = s.signals();
        let last = |n: &str| h.value(h.resolve(n).unwrap(), h.len() - 1);
        assert_eq!(
            [last("a/it.y"), last("b/it.y"), last("c.y")],
            [1.0, 2.0, 2.0],
            "{clock}"
        );
        let d = within(folder, || {
            Diagram::new(
                &ModelFile::from_json(&m.to_string()).unwrap().0,
                &registry(),
            )
        });
        assert!(d
            .nodes
            .iter()
            .all(|n| n.error.is_none() && n.outputs.len() == 1));
    }
}

/// A study runs a model with a plugin's block as any other.
#[test]
fn a_study_varies_a_plugins_block() {
    let mut m = example("spring.ssbx.json");
    m["run"]["t_end"] = json!(2);
    m.as_object_mut().unwrap().remove("controls");
    let folder = examples();
    let end = |k: f64| {
        let mut one = m.clone();
        one["blocks"][0]["params"] = json!({"k": k});
        *of(&outputs(&folder, &one), "spring.x").last().unwrap()
    };
    let study = json!({"format": 1, "plugins": m["plugins"], "models": {"spring": m},
        "run": {"dt": 0.01, "t_end": 1}, "blocks": [{"name": "sweep", "type": "study",
            "model": "spring", "sample": {"design": "grid",
                "params": [{"param": "spring.k", "range": [1, 9], "points": 2}],
                "reduce": {"x": "final(spring.x)"}}}]});
    let got = of(&outputs(&folder, &study), "sweep.x");
    assert_eq!(got[..2], [end(1.0), end(9.0)]);
}

/// A model whose plugin's code is missing is shown in full; only running
/// it is refused (ADR 0123 point 12).
#[test]
fn a_model_without_its_module_still_shows() {
    let p = stepping(
        "missing",
        json!({"inputs": [{"name": "u", "unit": "m"}]}),
        "",
    );
    std::fs::remove_file(p.join("b.wasm")).unwrap();
    let e = error(&p);
    assert!(e.contains("b.wasm"), "{e}");
    let d = within(beside(&p), || {
        let f = ModelFile::from_json(&model_of(&p).to_string()).unwrap().0;
        Diagram::new(&f, &registry())
    });
    let n = &d.nodes[0];
    assert!(n.error.as_ref().is_some_and(|e| e.contains("b.wasm")));
    assert_eq!(
        (n.inputs[0].name.as_str(), n.outputs[0].name.as_str()),
        ("u", "y")
    );
    let v = simsandbox_session::plugins::describe_folder(&p).unwrap();
    assert_eq!(v["blocks"]["b"]["interface"]["ports"][0]["unit"], "m");
    assert_eq!(v["blocks"]["b"]["methods"][0]["name"], "own");
}

#[test]
fn a_block_is_added_from_its_plugin() {
    within(&examples(), || {
        let r = registry();
        let text = r#"{"format": 1, "plugins": {"sat": "satellite"}, "blocks": []}"#;
        let mut f = ModelFile::from_json(text).unwrap().0;
        let offers = Diagram::new(&f, &r).plugin_offers;
        let names: Vec<&str> = offers.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["sat.sgp4", "sat.orbit"]);
        for type_name in ["sat.sgp4", "sat.orbit"] {
            let e = Edit::Add {
                type_name: type_name.into(),
                at: [0.0, 0.0],
            };
            apply_in(&mut f, &Scope::Model, &r, &e).unwrap();
        }
        assert_eq!(f.blocks[0].type_name, "sat.sgp4");
        assert_eq!(f.blocks[1].model.as_deref(), Some("sat.orbit"));
        let report = check(&f.to_json(), &r);
        assert_eq!(report["ok"], true, "{report}");
    });
}

#[test]
fn a_module_is_given_nothing_and_must_hold_its_functions() {
    let p = stepping("asks", json!({}), "");
    let asks = r#"(module (import "wasi" "clock" (func (result f64))))"#;
    std::fs::write(p.join("b.wasm"), wat::parse_str(asks).unwrap()).unwrap();
    assert!(error(&p).contains("no files, clock"), "{}", error(&p));
    write_module(&p, STARTS);
    let e = error(&p);
    assert!(e.contains("no function 'b_step'"), "{e}");
    std::fs::write(p.join("b.wasm"), "not code").unwrap();
    assert!(error(&p).contains("not a WebAssembly module"));
    // Outside the project it is not read (ADR 0092).
    let mut m = model_of(&stepping("elsewhere", json!({}), ""));
    m["plugins"]["p"] = json!("../elsewhere");
    let r = within(&p, || check(&m.to_string(), &registry()));
    assert!(r["errors"][0]["message"]
        .as_str()
        .unwrap()
        .contains("may not be read"));
}

#[test]
fn a_manifest_s_mistakes_are_told_where_they_are() {
    let p = stepping("mistakes", json!({}), "");
    let path = p.join("plugin.json");
    let good: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let block = |change: &dyn Fn(&mut Value)| {
        let mut m = good.clone();
        change(&mut m);
        std::fs::write(&path, m.to_string()).unwrap();
        let e = error(&p);
        std::fs::write(&path, good.to_string()).unwrap();
        e
    };
    type Change<'a> = &'a dyn Fn(&mut Value);
    let cases: [(Change, &str); 11] = [
        (
            &|m| m["blocks"]["b"]["outputs"][0]["unit"] = json!("parsnip"),
            "blocks.b.outputs[0].unit",
        ),
        (
            &|m| m["blocks"]["b"]["outputs"] = json!([]),
            "blocks.b.outputs",
        ),
        (
            &|m| m["blocks"]["b"]["outputs"][0]["reads"] = json!(["w"]),
            "no input 'w'",
        ),
        (
            &|m| m["blocks"]["b"]["method"]["accuracy"] = json!("verified"),
            "cannot be declared",
        ),
        (&|m| m["blocks"]["b"]["colour"] = json!("red"), "colour"),
        (&|m| m["code"]["contract"] = json!(2), "code.contract"),
        (
            &|m| m["blocks"]["b"]["reads_time"] = json!(false),
            "only a block without states",
        ),
        (
            &|m| m["code"] = json!({"contract": 1}),
            "either `wasm` or `process`",
        ),
        (
            &|m| m["views"] = json!({"v": {"summary": "s", "slots": []}}),
            "views.v.slots",
        ),
        (
            &|m| {
                let slot = json!({"name": "x", "unit": "parsec per"});
                m["views"] = json!({"v": {"summary": "s", "slots": [slot]}});
            },
            "views.v.slots[0].unit",
        ),
        (
            &|m| {
                m["blocks"]["c"] = m["blocks"]["b"].take();
                m["blocks"].as_object_mut().unwrap().remove("b");
            },
            "offers no block 'b' (it offers: c)",
        ),
    ];
    for (change, said) in cases {
        let e = block(change);
        assert!(e.contains(said), "{said}: {e}");
    }
}

#[test]
fn every_example_is_checked_and_its_tests_pass() {
    for name in ["spring", "satellite", "wander"] {
        let r = simsandbox_session::plugins::test(&examples().join(name), &registry());
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["warnings"], json!([]), "{name}");
        let model = std::fs::read_to_string(examples().join(format!("{name}.ssbx.json"))).unwrap();
        let r = within(&examples(), || {
            simsandbox_session::describe::check_with(&model, &registry(), true)
        });
        assert_eq!(
            (&r["ok"], &r["warnings"]),
            (&json!(true), &json!([])),
            "{r}"
        );
        assert_eq!(r["conversions"], json!([]), "{name}");
    }
}
