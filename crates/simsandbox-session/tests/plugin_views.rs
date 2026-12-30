//! Plugins' views in WebAssembly (ADR 0123 step 3): those of the example
//! packages of `examples/plugins`, and views written badly on purpose.

use serde_json::{json, Value};
use simsandbox_core::reading::{self, Context};
use simsandbox_file::ModelFile;
use simsandbox_plugins::host::{compile, Drawing, Instance};
use simsandbox_plugins::limits;
use simsandbox_session::describe::check;
use simsandbox_session::diagram::Diagram;
use simsandbox_session::examples::{registry, view_registry};
use simsandbox_session::raster::Image;
use simsandbox_session::render::{render_run, RenderOptions};
use simsandbox_session::views::Views;
use simsandbox_session::Session;
use std::path::{Path, PathBuf};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins")
}

fn within<T>(folder: &Path, f: impl FnOnce() -> T) -> T {
    reading::with(Context::open(Some(folder), &[]), f)
}

/// The model's views drawn, and the warnings.
fn drawn(folder: &Path, v: &Value) -> (Image, Vec<String>) {
    let o = RenderOptions {
        width: 320.0,
        height: 240.0,
        ..Default::default()
    };
    let mut warnings = Vec::new();
    let image = within(folder, || {
        let r = registry();
        render_run("m", &v.to_string(), &r, None, Vec::new(), &o, &mut warnings)
    });
    (image.unwrap(), warnings)
}

/// How many colours an image has: a view that drew nothing has few.
fn colours(i: &Image) -> usize {
    let each: std::collections::BTreeSet<&[u8]> = i.rgba.chunks(4).collect();
    each.len()
}

/// An ellipse in space whose numbers are in `unit`.
fn orbiting(unit: &str, size: f64) -> Value {
    json!({
        "format": 1,
        "plugins": {"sat": "satellite"},
        "run": {"dt": 1, "t_end": 6},
        "blocks": [{"name": "s", "type": "eq.equations", "equations": [
            format!("param a [{unit}] = {size}"),
            "param w [rad/s] = 1",
            format!("x = a*cos(w*t) [{unit}]"), format!("y = a*sin(w*t) [{unit}]"),
            format!("z = 0.5*a*sin(w*t) [{unit}]")
        ]}],
        "controls": {"views": [
            {"type": "sat.orbit", "bind": {"x": "s.x", "y": "s.y", "z": "s.z"}}
        ]}
    })
}

#[test]
fn signals_come_in_the_units_a_slot_takes() {
    let (km, warnings) = drawn(&examples(), &orbiting("km", 9000.0));
    assert_eq!(warnings, [""; 0]);
    assert!(colours(&km) > 20, "{}", colours(&km));
    let (m, _) = drawn(&examples(), &orbiting("m", 9e6));
    assert!(km.rgba == m.rgba, "the same orbit in metres");
    let (other, _) = drawn(&examples(), &orbiting("m", 9e6 * 2.0));
    assert!(km.rgba != other.rgba);
    // Not a length: said by `check`, and not drawn.
    let r = within(&examples(), || {
        check(&orbiting("kg", 1.0).to_string(), &registry())
    });
    let w = r["warnings"][0].as_str().unwrap();
    assert!(
        w.contains("slot 'x': 's.x': it takes a signal in km; this one is in kg"),
        "{w}"
    );
}

#[test]
fn a_view_is_turned_and_saved_as_it_is() {
    let mut v = orbiting("km", 9000.0);
    let (as_new, _) = drawn(&examples(), &v);
    v["controls"]["views"][0]["camera"] = json!({"yaw": 1.0, "pitch": 0.5, "zoom": 1.5});
    let (turned, _) = drawn(&examples(), &v);
    assert!(as_new.rgba != turned.rgba);
    within(&examples(), || {
        let s = Session::load("m", &v.to_string(), &registry()).unwrap();
        let mut views = Views::new(view_registry());
        views.of_model(&s.file);
        let h = s.signals();
        assert_eq!(
            views.open(&s.available(&h), &s.file.controls.views),
            [""; 0]
        );
        assert_eq!(views.entries(), s.file.controls.views);
        // Added from the menu, its slots take the first signals that fit.
        assert!(views.add("sat.orbit", 0, &s.available(&h)));
        assert_eq!(views.entries()[1].bind, s.file.controls.views[0].bind);
        // Another model's plugins are not this one's.
        views.of_model(
            &ModelFile::from_json(r#"{"format": 1, "blocks": []}"#)
                .unwrap()
                .0,
        );
        assert!(views.registry.get("sat.orbit").is_none());
    });
}

#[test]
fn a_view_is_shown_on_the_canvas_and_described() {
    within(&examples(), || {
        let (f, _) = ModelFile::from_json(&orbiting("km", 9000.0).to_string()).unwrap();
        let mut d = Diagram::new(&f, &registry());
        let types = simsandbox_session::plugins::view_types(&view_registry(), &f);
        d.observe(&f, &types);
        let n = &d.nodes[1];
        assert_eq!((n.error.as_ref(), n.inputs.len()), (None, 3));
    });
    let v = simsandbox_session::plugins::describe_folder(&examples().join("satellite")).unwrap();
    assert_eq!(v["views"]["orbit"]["slots"][0]["unit"], "km");
    assert_eq!(v["views"]["orbit"]["camera"], true);
}

#[test]
fn a_view_that_is_not_there_says_so_and_is_kept() {
    let warned = |v: &Value| {
        let r = within(&examples(), || check(&v.to_string(), &registry()));
        assert_eq!(r["ok"], true, "{r}");
        r["warnings"][0].as_str().unwrap().to_string()
    };
    let mut v = orbiting("km", 9000.0);
    v["controls"]["views"][0]["type"] = json!("sat.orbits");
    let w = warned(&v);
    assert!(w.contains("the plugin offers sat.orbit;"), "{w}");
    v["controls"]["views"][0]["type"] = json!("moon.orbit");
    let w = warned(&v);
    assert!(w.contains("no plugin listed as 'moon'"), "{w}");
    // Its module gone: shown why, and saved back.
    let p = package("gone", "");
    std::fs::remove_file(p.join("v.wasm")).unwrap();
    let v = model_of("gone");
    within(p.parent().unwrap(), || {
        let s = Session::load("m", &v.to_string(), &registry()).unwrap();
        let mut views = Views::new(view_registry());
        views.of_model(&s.file);
        let h = s.signals();
        let w = views.open(&s.available(&h), &s.file.controls.views);
        assert!(
            w[0].contains("v.wasm") && w[0].ends_with("not drawn"),
            "{w:?}"
        );
        assert_eq!(views.entries(), s.file.controls.views);
    });
}

/// A package `name` of one view, `v`, whose draw function is `body` in
/// WebAssembly's text form. `$put` adds a number to its picture.
fn package(name: &str, body: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("plugin-views")
        .join(name);
    std::fs::create_dir_all(&folder).unwrap();
    let text = format!(
        r#"(module (memory (export "memory") 1) (global $kept (mut f64) (f64.const 0))
           (data (i32.const 16) "too cold\00")
           (func $put (param $c i32) (param $x f64) (local $v i32) (local $n i32)
             (local.set $v (i32.load offset=76 (local.get $c)))
             (local.set $n (i32.load offset=164 (local.get $v)))
             (f64.store (i32.add (i32.load offset=156 (local.get $v))
                                 (i32.mul (i32.const 8) (local.get $n))) (local.get $x))
             (i32.store offset=164 (local.get $v) (i32.add (local.get $n) (i32.const 1))))
           (func (export "v_draw") (param $c i32) {body}))"#
    );
    std::fs::write(folder.join("v.wasm"), wat::parse_str(text).unwrap()).unwrap();
    let m = json!({"format": 1, "name": name, "version": "1", "summary": "Made for a test.",
        "license": "MIT", "code": {"wasm": "v.wasm", "contract": 1},
        "views": {"v": {"summary": "A view.", "slots": [{"name": "x"}]}}});
    std::fs::write(folder.join("plugin.json"), m.to_string()).unwrap();
    folder
}

fn model_of(package: &str) -> Value {
    json!({
        "format": 1,
        "plugins": {"p": package},
        "run": {"dt": 1, "t_end": 2},
        "blocks": [{"name": "s", "type": "eq.equations", "equations": ["x = t [s]"]}],
        "controls": {"views": [{"type": "p.v", "bind": {"x": "s.x"}}]}
    })
}

/// A disc at 20, 20.
const DISC: &str = "(call $put (local.get $c) (f64.const 3)) \
    (call $put (local.get $c) (f64.const 1)) (call $put (local.get $c) (f64.const 0)) \
    (call $put (local.get $c) (f64.const 0)) (call $put (local.get $c) (f64.const 1)) \
    (call $put (local.get $c) (f64.const 20)) (call $put (local.get $c) (f64.const 20)) \
    (call $put (local.get $c) (f64.const 9))";

/// What `render` warns of and `plugin test` finds.
fn faults(name: &str, body: &str) -> (String, Value) {
    let p = package(name, body);
    let (_, warnings) = drawn(p.parent().unwrap(), &model_of(name));
    let r = simsandbox_session::plugins::test(&p, &registry());
    (warnings.join("; "), r)
}

#[test]
fn a_view_drawn_badly_says_why() {
    let (w, r) = faults("disc", DISC);
    assert_eq!((w.as_str(), &r["ok"]), ("", &json!(true)), "{r}");
    let part = "(call $put (local.get $c) (f64.const 3))";
    let full = "(i32.store offset=164 (i32.load offset=76 (local.get $c)) (i32.const 2000000000))";
    for (name, body, said) in [
        ("crash", "unreachable", "v_draw: wasm trap"),
        ("part", part, "ends in the middle of a shape"),
        ("full", full, "is more than 131072 numbers"),
        (
            "unknown",
            &DISC.replacen("f64.const 3", "f64.const 9", 1),
            "an unknown shape, 9",
        ),
    ] {
        let (w, r) = faults(name, body);
        assert!(
            w.starts_with("controls.views[0]: ") && w.contains(said),
            "{w}"
        );
        assert_eq!(r["ok"], false, "{name}");
        let e = r["views"]["v"]["errors"][0]["message"].as_str().unwrap();
        assert!(e.contains(said), "{e}");
    }
    // Its own words: values it does not take, which is not a fault.
    let fail = "(i32.store offset=4 (local.get $c) (i32.const 16))";
    let (w, r) = faults("cold", fail);
    assert!(w.contains("too cold"), "{w}");
    assert_eq!(r["ok"], true);
    assert!(r["warnings"][0].as_str().unwrap().contains("too cold"));
}

#[test]
fn a_view_that_remembers_is_found() {
    let grows = format!(
        "(global.set $kept (f64.add (global.get $kept) (f64.const 1))) {}",
        DISC.replace("f64.const 9", "f64.const 1")
            .replace("(f64.const 20))", "(global.get $kept))")
    );
    let (_, r) = faults("remembers", &grows);
    let e = r["views"]["v"]["errors"][0]["message"].as_str().unwrap();
    assert!(e.contains("keeps something between pictures"), "{e}");
}

/// A view that takes too long is stopped, and then asked no more: the
/// four frames an image is made of cost one wait.
#[test]
fn a_view_that_hangs_is_stopped_once() {
    let p = package("hangs", "(loop $l (br $l))");
    // Long, so that a busy machine's delays are not taken for a second wait.
    limits::cap_this_thread(3.0);
    let began = std::time::Instant::now();
    let (_, w) = drawn(p.parent().unwrap(), &model_of("hangs"));
    limits::cap_this_thread(0.0);
    assert!(
        w[0].contains("v_draw: stopped: one call took more"),
        "{w:?}"
    );
    let took = began.elapsed().as_secs_f64();
    assert!((3.0..6.0).contains(&took), "one wait of 3 s took {took} s");
}

/// The numbers of the examples' pictures, held to the same bits on every
/// system CI runs on.
#[test]
fn pictures_are_the_same_bits_everywhere() {
    let hash = |package: &str, view: &str, slots: usize, style: &[f64]| {
        let module = std::fs::read(examples().join(format!("{package}/{package}.wasm"))).unwrap();
        let i = Instance::view(&compile(&module).unwrap(), view).unwrap();
        // Numbers that are the same everywhere: no sines of ours.
        let n = 300;
        let signals = (0..slots * n).map(|k| ((k * k) % 97) as f64 * 150.0 - 7000.0);
        let d = Drawing {
            numbers: [
                400.0, 300.0, 0.8, 0.6, 0.0, -0.36, 0.48, 0.8, 0.48, -0.64, 0.6, 1.25, 0.9, 0.9,
                0.9, 1.0,
            ],
            dark: true,
            style: style.to_vec(),
            counts: vec![1; slots],
            t: (0..n).map(|k| k as f64).collect(),
            signals: signals.collect(),
        };
        let p = i.draw(&d).unwrap();
        assert!(p.len() > 50);
        p.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, v| {
            (h ^ v.to_bits()).wrapping_mul(0x0100_0000_01b3)
        })
    };
    assert_eq!(
        [
            hash("spring", "coil", 1, &[]),
            hash("satellite", "orbit", 3, &[]),
            hash("wander", "walk", 2, &[0.8]),
        ],
        [
            15018900122342236376,
            14687721930965983227,
            671167403591188513
        ]
    );
}
