//! What the plugin ADR rests on: see README.md.

use serde_json::{json, Value};
use simsandbox_core::block::{Block, StepIo};
use simsandbox_core::reading;
use simsandbox_core::registry::BlockConfig;
use simsandbox_session::{render, run, Session};
use std::path::{Path, PathBuf};
use wasm_plugin::block::{remembers, BLOCK};
use wasm_plugin::host::{compile, Arg, Instance};
use wasm_plugin::{registry, view_registry};

fn here() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn text(file: &str) -> String {
    std::fs::read_to_string(here().join(file)).unwrap()
}

fn open<T>(f: impl FnOnce() -> T) -> T {
    reading::opening(Some(&here()), f)
}

fn columns(text: &str) -> Vec<(String, Vec<f64>)> {
    let r = open(|| run::run(text, &registry(), None, None)).unwrap();
    let mut out = Vec::new();
    r.write_csv(&mut out).unwrap();
    let csv = String::from_utf8(out).unwrap();
    let mut lines = csv.lines();
    let mut c: Vec<(String, Vec<f64>)> = lines
        .next()
        .unwrap()
        .split(',')
        .map(|n| (n.to_string(), vec![]))
        .collect();
    for l in lines {
        for (c, v) in c.iter_mut().zip(l.split(',')) {
            c.1.push(v.parse().unwrap());
        }
    }
    c
}

fn hash(c: &[(String, Vec<f64>)]) -> String {
    // FNV-1a over the bits.
    let bytes = c
        .iter()
        .flat_map(|(_, v)| v)
        .flat_map(|v| v.to_bits().to_le_bytes());
    let h = bytes.fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    });
    format!("{h:016x}")
}

fn config(plugin: &Path, block: &str) -> BlockConfig {
    BlockConfig {
        settings: [
            ("plugin".into(), plugin.display().to_string()),
            ("block".into(), block.into()),
        ]
        .into(),
        ..Default::default()
    }
}

fn satellite() -> BlockConfig {
    config(Path::new("plugins/satellite/satellite.plugin.json"), "sgp4")
}

/// Existing code, unchanged, gives the results published with it: every
/// verification satellite, to the digits printed.
#[test]
fn sgp4_gives_its_published_results() {
    let cases: Vec<Value> =
        serde_json::from_str(&text("plugins/satellite/verification.json")).unwrap();
    let b = open(|| registry().build(BLOCK, "s", &satellite())).unwrap();
    let (mut worst, mut rows) = ([0.0f64; 2], 0);
    for c in &cases {
        let p: Vec<f64> = serde_json::from_value(c["params"].clone()).unwrap();
        // Its elements are impossible: the code reports an error, and the
        // published file repeats the line before.
        if c["satellite"] == 33334 {
            assert!(outputs(&*b, 0.0, &p).iter().all(|v| v.is_nan()));
            continue;
        }
        for row in c["rows"].as_array().unwrap() {
            let row: Vec<f64> = serde_json::from_value(row.clone()).unwrap();
            let y = outputs(&*b, row[0] * 60.0, &p);
            for k in 0..6 {
                let d = (y[k] - row[k + 1]).abs();
                assert!(d.is_finite(), "{} at {}", c["satellite"], row[0]);
                worst[k / 3] = worst[k / 3].max(d);
            }
            rows += 1;
        }
    }
    println!(
        "{} satellites, {rows} rows, largest difference {:e} km, {:e} km/s",
        cases.len(),
        worst[0],
        worst[1]
    );
    assert!(rows > 150 && worst[0] < 1e-6 && worst[1] < 1e-8);
}

fn outputs(b: &dyn Block, t: f64, p: &[f64]) -> Vec<f64> {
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
    b.compute_outputs(t, io).unwrap();
    y
}

/// The same bits on every system: CI runs this on Linux, Windows and macOS
/// (x86-64 and Arm).
#[test]
fn results_are_the_same_bits_everywhere() {
    let sat = hash(&columns(&text("satellite.ssbx.json")));
    let spring = hash(&columns(&text("spring.ssbx.json")));
    println!(
        "satellite {sat} spring {spring} on {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    assert_eq!((&*sat, &*spring), ("3e12f3ebeb736dee", "c9a0cd804b613027"));
}

/// A plugin's equations are fused with typed ones: the bits of the same
/// spring written as typed equations.
#[test]
fn a_plugins_equations_are_solved_with_their_neighbours() {
    let plugin = text("spring.ssbx.json");
    let mut typed: Value = serde_json::from_str(&plugin).unwrap();
    typed["blocks"][0] = json!({"name": "spring", "type": "eq.equations", "equations": [
        "input push [m/s^2]", "param k [1/s^2] = 4", "param c [1/s] = 0.3", 
        "state x [m] = 1", "state v [m/s] = 0", "dx/dt = v", "dv/dt = push - k*x - c*v"]});
    let s = open(|| Session::load("spring", &plugin, &registry())).unwrap();
    assert!(
        s.labels().unwrap().held.is_empty(),
        "no wire is held over the step"
    );
    let (a, b) = (columns(&plugin), columns(&typed.to_string()));
    let of = |c: &[(String, Vec<f64>)], n: &str| c.iter().find(|c| c.0 == n).unwrap().1.clone();
    for n in ["spring.x", "controller.push"] {
        assert_eq!(of(&a, n), of(&b, n), "{n}");
    }
}

#[test]
fn a_run_rewound_gives_the_same_bits() {
    open(|| {
        let mut s = Session::load("s", &text("spring.ssbx.json"), &registry()).unwrap();
        s.run_until(4.0).unwrap();
        let end = |s: &Session| {
            let h = s.signals();
            let x = h.resolve("spring.x").unwrap();
            h.value(x, h.len() - 1).to_bits()
        };
        let first = end(&s);
        s.rewind_to(1.0);
        s.run_until(4.0).unwrap();
        assert_eq!(end(&s), first);
    });
}

#[test]
fn the_view_draws_headless() {
    open(|| {
        let mut s = Session::load("s", &text("satellite.ssbx.json"), &registry()).unwrap();
        s.run_until(43200.0).unwrap();
        let o = render::RenderOptions {
            view: Some(0),
            width: 300.0,
            height: 300.0,
            ..Default::default()
        };
        let (_, warnings) = render::render(&s, view_registry(), &o).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let v = open(|| view(&text("plugins/orbit_view/orbit_view.plugin.json")));
        let xyz: Vec<f64> = [7000.0, 0.0, 0.0, 7000.0, 0.0, 0.0].into();
        let p = wasm_plugin::view::draw(&v, "orbit_draw", [300.0, 300.0], &xyz, 3).unwrap();
        let shapes = wasm_plugin::view::shapes(&p, egui::Pos2::ZERO).unwrap();
        assert!(shapes.len() > 100);
        // A picture that is cut short is refused, not drawn.
        assert!(wasm_plugin::view::shapes(&p[..p.len() - 1], egui::Pos2::ZERO).is_err());
    });
}

fn view(manifest: &str) -> Instance {
    let m: wasm_plugin::manifest::Manifest = serde_json::from_str(manifest).unwrap();
    let bytes = std::fs::read(here().join("plugins/orbit_view").join(m.module)).unwrap();
    Instance::new(&compile(&bytes).unwrap(), 1 << 19).unwrap()
}

/// A plugin written badly on purpose.
fn broken(dir: &str, body: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let wat = format!(r#"(module (memory (export "memory") 1 {body}"#);
    std::fs::write(dir.join("b.wasm"), wat::parse_str(wat).unwrap()).unwrap();
    let m = json!({"format": "simsandbox.plugin.spike", "module": "b.wasm", "blocks": {"b": {
        "summary": "", "outputs": [{"name": "y", "unit": ""}], "states": ["x"],
        "method": {"name": "own", "speed": "realtime", "accuracy": "qualitative"}}}});
    std::fs::write(dir.join("b.plugin.json"), m.to_string()).unwrap();
    dir.join("b.plugin.json")
}

const REST: &str = r#")
  (func (export "simsandbox_memory") (param i32) (result i32) (i32.const 1024))
  (func (export "b_init") (param i32 i32))
  (func (export "b_outputs") (param f64 i32 i32 i32 i32)
    (f64.store (local.get 4) (f64.load (local.get 3))))"#;

fn stepping(dir: &str, step: &str) -> PathBuf {
    broken(
        dir,
        &format!("{REST} (func (export \"b_step\") (param f64 f64 i32 i32 i32) {step}))"),
    )
}

fn one_step(plugin: &Path) -> Result<Option<u64>, String> {
    let dir = plugin.parent().unwrap();
    reading::opening(Some(dir), || {
        remembers("b", &config(plugin, "b"), 20, 0.1).map_err(|e| e.to_string())
    })
}

#[test]
fn a_plugin_that_remembers_is_found_and_its_memory_can_be_rewound() {
    // It counts its calls outside the state.
    let count = "(f64.store (i32.const 0) (f64.add (f64.load (i32.const 0)) (f64.const 1)))
                 (f64.store (local.get 4) (f64.load (i32.const 0)))";
    let plugin = stepping("remembers", count);
    assert_eq!(one_step(&plugin).unwrap(), Some(1));
    // Neither plugin of the spike does.
    open(|| {
        let spring = config(Path::new("plugins/hello/hello.plugin.json"), "spring");
        assert_eq!(remembers("s", &spring, 50, 0.01).unwrap(), None);
        assert_eq!(remembers("s", &satellite(), 50, 600.0).unwrap(), None);
    });
    // Existing code that cannot give up its state: its whole memory is one.
    let bytes = std::fs::read(plugin.with_file_name("b.wasm")).unwrap();
    let i = Instance::new(&compile(&bytes).unwrap(), 8).unwrap();
    let step = || {
        let mut x = [0.0];
        i.call(
            "b_step",
            &mut [
                Arg::Num(0.0),
                Arg::Num(0.1),
                Arg::In(&[]),
                Arg::In(&[]),
                Arg::Out(&mut x),
            ],
        )
        .unwrap();
        x[0]
    };
    step();
    let kept = i.snapshot();
    assert_eq!((step(), step()), (2.0, 3.0));
    i.restore(&kept);
    assert_eq!((step(), step()), (2.0, 3.0));
}

#[test]
fn a_plugin_that_hangs_crashes_or_asks_for_more_is_stopped_with_a_reason() {
    let hang = one_step(&stepping("hangs", "(loop (br 0))")).unwrap_err();
    assert!(hang.contains("stopped after 2 s"), "{hang}");
    let crash = one_step(&stepping("crashes", "unreachable")).unwrap_err();
    assert!(crash.contains("unreachable"), "{crash}");
    let outside = one_step(&stepping(
        "outside",
        "(f64.store (i32.const 65536) (f64.const 1))",
    ));
    assert!(outside.unwrap_err().contains("out of bounds"));
    // Memory past the limit is refused: the module is told so.
    let greedy = "(if (i32.ne (memory.grow (i32.const 2000)) (i32.const -1)) (then unreachable))";
    assert_eq!(one_step(&stepping("greedy", greedy)), Ok(None));
    // A clock, say.
    let asks = wat::parse_str(r#"(module (import "wasi" "clock" (func (result f64))))"#).unwrap();
    let e = compile(&asks).err().unwrap();
    assert!(e.contains("given nothing"), "{e}");
}

/// The module is one more file a model names: outside the project it is
/// refused (ADR 0092).
#[test]
fn a_plugin_outside_the_project_is_refused() {
    let plugin = stepping("elsewhere", "");
    let e = reading::opening(Some(&here().join("plugins")), || {
        registry().build(BLOCK, "b", &config(&plugin, "b"))
    });
    assert!(e.err().unwrap().to_string().contains("may not be read"));
}
