use super::*;
use crate::examples::{registry, EXAMPLES};
use crate::session::Replayed;
use serde_json::json;

fn load(text: &str) -> Session {
    Session::load("m", text, &registry()).unwrap()
}

/// A session of `old`'s model changed by `edits`, one after another, that
/// took its place.
fn after(old: &mut Session, edits: &[&dyn Fn(&mut ModelFile)]) -> Session {
    let (seen, _) = ModelFile::from_json(&old.save_json(1.0, None).unwrap()).unwrap();
    let mut file = seen.clone();
    let mut renames = Renames::default();
    for e in edits {
        let before = file.clone();
        e(&mut file);
        renames.follow(&before, &file);
    }
    let mut new = load(&file.to_json());
    new.take_over(old.pass_on(&seen, renames).unwrap());
    new
}

/// Everything the run holds now, not a number included.
fn all(s: &mut Session) -> String {
    s.apply_due();
    format!("{:?}", s.sim.point().unwrap())
}

fn steps(s: &mut Session, n: usize) {
    for _ in 0..n {
        s.step().unwrap();
    }
}

fn went_on(s: &mut Session) -> Vec<String> {
    match s.take_became() {
        Some(Became::WentOn { started, .. }) => started,
        x => panic!("{x:?}"),
    }
}

fn why(s: &mut Session) -> String {
    match s.take_became() {
        Some(Became::Restarted { why }) => why.unwrap_or_default(),
        x => panic!("{x:?}"),
    }
}

fn eq(blocks: serde_json::Value, rest: serde_json::Value) -> String {
    let mut m = json!({"format": 1, "run": {"dt": 0.01}});
    m["blocks"] = blocks;
    for (k, v) in rest.as_object().into_iter().flatten() {
        m[k] = v.clone();
    }
    m.to_string()
}

fn equations(name: &str, lines: &[&str]) -> serde_json::Value {
    json!({"name": name, "type": "eq.equations", "equations": lines})
}

fn state(s: &Session, block: &str) -> Vec<f64> {
    s.sim.state(s.ids[block]).to_vec()
}

fn set_equations(block: &'static str, lines: &'static [&'static str]) -> impl Fn(&mut ModelFile) {
    move |f| {
        let b = f.blocks.iter_mut().find(|b| b.name == block).unwrap();
        // Its values as its new text has them, as the form writes them.
        b.params.clear();
        b.equations = lines.iter().map(|l| l.to_string()).collect();
    }
}

/// Every example: one clock and several, fused, tables, random draws,
/// grids, plugins, activated parts.
#[test]
fn an_edit_that_changes_nothing_gives_the_same_bits() {
    let went = std::sync::Mutex::new(0);
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(e) = EXAMPLES.get(k) else {
                    return;
                };
                let folder = e.folder();
                let context = simsandbox_core::reading::Context::open(folder.as_deref(), &[]);
                simsandbox_core::reading::with(context, || {
                    let one = || {
                        Session::load_in(e.name, e.text, &registry(), folder.as_deref()).unwrap()
                    };
                    let (mut plain, mut old) = (one(), one());
                    if plain.timeless() || plain.iterates() {
                        return;
                    }
                    steps(&mut plain, 14);
                    steps(&mut old, 7);
                    let text = old.save_json(1.0, None).unwrap();
                    let (seen, _) = ModelFile::from_json(&text).unwrap();
                    let mut new =
                        Session::load_in(e.name, &text, &registry(), folder.as_deref()).unwrap();
                    new.take_over(old.pass_on(&seen, Renames::default()).unwrap());
                    assert_eq!(went_on(&mut new), Vec::<String>::new(), "{}", e.name);
                    steps(&mut new, 7);
                    assert!(all(&mut plain) == all(&mut new), "{}", e.name);
                    *went.lock().unwrap() += 1;
                });
            });
        }
    });
    assert!(went.into_inner().unwrap() > 15);
}

#[test]
fn states_keep_their_values_and_new_ones_start() {
    let text = eq(
        json!([
            equations(
                "a",
                &[
                    "param k = 0.5",
                    "state x = 2",
                    "state v",
                    "dx/dt = -k*x + v",
                    "dv/dt = -x"
                ]
            ),
            equations("gone", &["state z", "dz/dt = 1"])
        ]),
        json!({}),
    );
    let mut old = load(&text);
    steps(&mut old, 50);
    let was = state(&old, "a");
    let t = old.time();
    let mut new = after(
        &mut old,
        &[&|f: &mut ModelFile| {
            f.blocks[0].equations = [
                "param k = 0.5",
                "state v",
                "state w = 7",
                "state x = 2",
                "dv/dt = -2*x",
                "dw/dt = x",
                "dx/dt = -k*x + v",
            ]
            .map(String::from)
            .to_vec();
            f.blocks.truncate(1);
            f.blocks.push(
                serde_json::from_value(equations("b", &["state y = 3", "dy/dt = -y"])).unwrap(),
            );
        }],
    );
    assert_eq!(went_on(&mut new), ["a.w", "b"]);
    assert_eq!(new.time(), t);
    // In their new order.
    assert_eq!(state(&new, "a"), [was[1], 7.0, was[0]]);
    assert_eq!(state(&new, "b"), [3.0]);
    // Outputs are the new version's at once, and it runs on.
    let h = new.signals();
    let y = h.resolve("b.y").unwrap();
    assert_eq!(h.value(y, h.len() - 1), 3.0);
    drop(h);
    steps(&mut new, 1);
    assert!((new.time() - t - 0.01).abs() < 1e-12);
}

#[test]
fn a_renamed_block_or_state_keeps_its_value() {
    let text = eq(
        json!([
            equations("a", &["state x = 2", "dx/dt = -x"]),
            equations("b", &["input u", "state y", "dy/dt = u - y"])
        ]),
        json!({"connections": [{"from": "a.x", "to": "b.u"}]}),
    );
    let mut old = load(&text);
    steps(&mut old, 30);
    let (a, b) = (state(&old, "a"), state(&old, "b"));
    let samples = old.signals().len();
    let past = |s: &Session, name: &str| {
        let h = s.signals();
        let r = h.resolve(name).unwrap();
        h.value(r, 10)
    };
    let x = past(&old, "a.x");
    let mut new = after(
        &mut old,
        &[
            &|f: &mut ModelFile| {
                f.blocks[0].name = "c".into();
                f.connections[0].from = "c.x".into();
            },
            // And, while that waits, its state, which its wire follows.
            &|f: &mut ModelFile| {
                set_equations("c", &["state r = 2", "dr/dt = -r"])(f);
                f.connections[0].from = "c.r".into();
            },
        ],
    );
    assert_eq!(went_on(&mut new), Vec::<String>::new());
    assert_eq!((state(&new, "c"), state(&new, "b")), (a, b));
    // Its curve goes on under its new name.
    assert_eq!(new.signals().len(), samples);
    assert_eq!(past(&new, "c.r"), x);
}

#[test]
fn a_state_in_another_unit_starts_and_another_size_restarts() {
    let one = equations(
        "a",
        &[
            "state x [m] = 1",
            "state y = 4",
            "param r [1/s] = 0",
            "dx/dt = r*x",
            "dy/dt = r*y",
        ],
    );
    let mut old = load(&eq(json!([one]), json!({})));
    steps(&mut old, 20);
    let mut new = after(
        &mut old,
        &[&set_equations(
            "a",
            &[
                "state x [kg] = 2",
                "state y = 5",
                "param r [1/s] = 0",
                "dx/dt = r*x",
                "dy/dt = r*y",
            ],
        )],
    );
    assert_eq!(went_on(&mut new), ["a.x"]);
    assert_eq!(state(&new, "a"), [2.0, 4.0]);
    steps(&mut new, 1);
    let mut wide = after(
        &mut new,
        &[&set_equations(
            "a",
            &[
                "grid k = 0 .. 3, 3",
                "state x[k] [kg] = 2",
                "state y = 5",
                "param r [1/s] = 0",
                "dx/dt = r*x",
                "dy/dt = r*y",
            ],
        )],
    );
    assert_eq!(why(&mut wide), "the size of a.x changed from 1 to 3");
    assert_eq!(
        (wide.time(), state(&wide, "a")),
        (0.0, vec![2.0, 2.0, 2.0, 5.0])
    );
}

#[test]
fn a_run_with_other_clocks_restarts_and_says_why() {
    let used = |dt: f64| {
        json!({"format": 1, "run": {"dt": dt},
               "blocks": [equations("body", &["state x", "dx/dt = 1"])]})
    };
    let text = eq(
        json!([{"name": "car", "model": "car"}, equations("a", &["state x = 1", "dx/dt = -x"])]),
        json!({"models": {"car": used(0.05)}}),
    );
    let mut old = load(&text);
    steps(&mut old, 20);
    let mut same = after(
        &mut old,
        &[&|f: &mut ModelFile| f.blocks[0].name = "van".into()],
    );
    assert_eq!(went_on(&mut same), Vec::<String>::new());
    assert!(state(&same, "van/body")[0] > 0.1);
    steps(&mut same, 3);
    let mut new = after(
        &mut same,
        &[&|f: &mut ModelFile| f.models.get_mut("car").unwrap()["run"]["dt"] = 0.02.into()],
    );
    assert_eq!(why(&mut new), "its clocks changed");
    assert_eq!(new.time(), 0.0);
}

#[test]
fn at_the_start_and_with_nothing_in_time_it_restarts_without_a_word() {
    let text = eq(
        json!([equations("a", &["state x = 1", "dx/dt = -x"])]),
        json!({}),
    );
    let mut old = load(&text);
    let mut new = after(
        &mut old,
        &[&set_equations("a", &["state x = 5", "dx/dt = -x"])],
    );
    assert_eq!(why(&mut new), "");
    assert_eq!((new.time(), state(&new, "a")[0]), (0.0, 5.0));
}

fn scheduled() -> Session {
    load(&eq(
        json!([equations(
            "a",
            &[
                "param k = 1",
                "param p = 0",
                "state x = 1",
                "dx/dt = -k*x + p"
            ]
        )]),
        json!({"run": {"dt": 0.01, "inputs": [
            {"t": 0.1, "set": "a.k", "to": 2.0}, {"t": 0.5, "set": "a.k", "to": 3.0}]}}),
    ))
}

#[test]
fn values_the_schedule_and_the_user_set_go_on_too() {
    let (mut old, mut plain) = (scheduled(), scheduled());
    steps(&mut old, 20);
    steps(&mut plain, 20);
    let (seen, _) = ModelFile::from_json(&old.save_json(1.0, None).unwrap()).unwrap();
    let mut new = load(&seen.to_json());
    // While the edit was checked the run went on, and a value was set.
    for s in [&mut old, &mut plain] {
        steps(s, 10);
        s.set_param_key("a.p", 0.25).unwrap();
    }
    new.take_over(old.pass_on(&seen, Renames::default()).unwrap());
    went_on(&mut new);
    for s in [&mut new, &mut plain] {
        steps(s, 40);
    }
    assert_eq!(new.sim.param(new.ids["a"], "k").unwrap(), 3.0);
    assert!(all(&mut new) == all(&mut plain));
    // Restarted, it starts from the model's own value again.
    new.restart().unwrap();
    assert_eq!(new.sim.param(new.ids["a"], "k").unwrap(), 1.0);
    assert_eq!((new.time(), state(&new, "a")[0]), (0.0, 1.0));
    assert!(new.signals().marks().is_empty() && new.went_on_at().is_none());
}

#[test]
fn a_run_that_went_on_is_saved_and_replayed_bit_for_bit() {
    let mut old = scheduled();
    steps(&mut old, 33);
    let mut new = after(
        &mut old,
        &[&set_equations(
            "a",
            &[
                "param k = 1",
                "param p = 0",
                "state x = 1",
                "state y",
                "dx/dt = -k*x + p",
                "dy/dt = x",
            ],
        )],
    );
    assert_eq!(went_on(&mut new), ["a.y"]);
    let at = new.time();
    // At once, and later.
    new.set_param_key("a.p", 1.5).unwrap();
    steps(&mut new, 10);
    new.set_param_key("a.p", 0.5).unwrap();
    steps(&mut new, 20);
    let run = new.run_file("m.ssbx.json", "r", "", "").unwrap();
    let text = run.to_json();
    let run = simsandbox_file::runs::RunFile::from_json(&text).unwrap();
    assert_eq!(run.to_json(), text);
    let model = new.start_file().clone();
    let replay = run.apply_to(&model).to_json();
    let mut again = load(&replay);
    again.replay(Replayed::from(&run)).unwrap();
    assert_eq!(again.time(), at);
    steps(&mut again, 30);
    assert!(all(&mut again) == all(&mut new));
    // As it is run without the window.
    let r = crate::run::run_with(&replay, &registry(), Some(new.time()), None, &run).unwrap();
    let last = |name: &str| {
        *r.outputs
            .iter()
            .find(|o| o.name == name)
            .unwrap()
            .values
            .last()
            .unwrap()
    };
    assert_eq!([last("a.x"), last("a.y")].to_vec(), state(&new, "a"));
    assert_eq!(r.index[0].1.first(), Some(&at));
    assert_eq!(r.index[0].1.len(), 31);
}

#[test]
fn curves_from_before_the_edit_stay_with_a_mark() {
    let text = eq(
        json!([
            equations("a", &["state x = 1", "dx/dt = -x"]),
            equations("b", &["state y", "dy/dt = 1"])
        ]),
        json!({"controls": {"recorder": {"every": 5}}}),
    );
    let mut old = load(&text);
    steps(&mut old, 50);
    let mut new = after(
        &mut old,
        &[&|f: &mut ModelFile| {
            f.blocks.truncate(1);
            set_equations("a", &["state x = 1", "dx/dt = -x", "s = 2*x"])(f);
        }],
    );
    went_on(&mut new);
    let t = new.time();
    steps(&mut new, 10);
    let h = new.signals();
    assert_eq!((h.len(), h.marks()), (61, &[t][..]));
    assert!(h.resolve("b.y").is_none());
    let s = h.resolve("a.s").unwrap();
    assert!(h.value(s, 49).is_nan());
    assert!((h.value(s, 50) - 2.0 * (-t).exp()).abs() < 1e-3);
    drop(h);
    // It rewinds to the edit and not before; nothing before it can be
    // computed again.
    assert!(!new.has_gaps());
    assert_eq!(new.history_range().0, t);
    new.rewind_to(0.0);
    assert_eq!(new.time(), t);
    assert_eq!(new.signals().marks(), [t]);
}

#[test]
fn a_probe_goes_on_with_its_recording_and_its_file() {
    let probes = json!([
        {"name": "x", "record": ["a.x"], "to": "x.csv", "stream": true},
        {"name": "other", "record": ["a.x"], "every": {"seconds": 0.1}}]);
    let text = eq(
        json!([equations("a", &["state x = 1", "dx/dt = -x"])]),
        json!({"controls": {"probes": probes}}),
    );
    let dir = std::env::temp_dir().join(format!("simsandbox-goes-on-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let run = |edited: bool| {
        let mut s = load(&text);
        s.set_probe_dir(Some(dir.clone()));
        s.record_all_probes();
        s.restart().unwrap();
        steps(&mut s, 25);
        if edited {
            s = after(
                &mut s,
                &[&|f: &mut ModelFile| {
                    f.blocks
                        .push(serde_json::from_value(equations("b", &["y = 1"])).unwrap());
                }],
            );
            went_on(&mut s);
            s.set_probe_dir(Some(dir.clone()));
        }
        steps(&mut s, 25);
        s.flush(true);
        let seen = |name: &str| {
            let h = s.probe(name).unwrap();
            let h = h.read();
            let x = h.resolve("a.x").unwrap();
            (h.times().to_vec(), h.values(x).to_vec())
        };
        let file = std::fs::read_to_string(dir.join("x.csv"));
        let file = file.unwrap_or_else(|e| panic!("{edited}: {e}: {:?}", s.warnings));
        (seen("x"), seen("other"), file)
    };
    let (plain, edited) = (run(false), run(true));
    assert_eq!(plain.2.lines().count(), 52);
    assert!(plain == edited, "{plain:?}\n{edited:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_run_file_that_went_on_is_read_as_every_interface_reads_it() {
    let mut old = scheduled();
    steps(&mut old, 30);
    let mut new = after(
        &mut old,
        &[&set_equations(
            "a",
            &[
                "param k = 1",
                "param p = 0",
                "state x = 1",
                "dx/dt = -k*x + 2*p",
            ],
        )],
    );
    went_on(&mut new);
    new.set_param_key("a.p", 1.0).unwrap();
    steps(&mut new, 20);
    let dir = std::env::temp_dir().join(format!("simsandbox-from-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = |n: &str| dir.join(n).to_string_lossy().into_owned();
    let (model, run) = (path("m.ssbx.json"), path("m.r.run.json"));
    std::fs::write(&model, new.start_file().to_json()).unwrap();
    std::fs::write(
        &run,
        new.run_file("m.ssbx.json", "r", "", "").unwrap().to_json(),
    )
    .unwrap();
    let end = |r: &crate::runs::Replay| {
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let r = crate::run::run_with(
            &r.text,
            &registry(),
            Some(new.time()),
            None,
            r.recorded.clone(),
        );
        let r = r.unwrap();
        *r.outputs
            .iter()
            .find(|o| o.name == "a.x")
            .unwrap()
            .values
            .last()
            .unwrap()
    };
    let read = |p: &str, i: Option<&str>| crate::runs::model_and_track(p, i, &registry()).unwrap();
    assert_eq!(end(&read(&run, None)), state(&new, "a")[0]);
    assert_eq!(end(&read(&model, Some(&run))), state(&new, "a")[0]);
    let report = crate::runs::check_run(&run, &registry());
    assert_eq!(
        (&report["ok"], &report["errors"]),
        (&json!(true), &json!([])),
        "{report}"
    );
    // Of another model it has the input only.
    let text = std::fs::read_to_string(&model).unwrap();
    std::fs::write(&model, text.replace("2*p", "3*p")).unwrap();
    let other = read(&model, Some(&run));
    assert!(other.recorded.from.is_none() && other.warnings[0].contains("another model"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// An unknown with two solutions stays on the one the run found, also
/// where its block changed or `E0` would give the other (ADR 0127).
#[test]
fn an_unknown_goes_on_from_its_solution() {
    let lines = |x0: &str, rest: &str| {
        vec![
            format!("unknown x = {x0}"),
            "x^2 = 4 + t".to_string(),
            format!("y = x{rest}"),
        ]
    };
    let text = |x0: &str, rest: &str| {
        let b = json!({"name": "a", "type": "eq.equations", "equations": lines(x0, rest)});
        eq(json!([b]), json!({}))
    };
    let x = |s: &Session| s.sim.output(s.ids["a"], "x").unwrap()[0];
    let mut old = load(&text("-1", ""));
    steps(&mut old, 10);
    assert!(x(&old) < -2.0);
    let mut new = after(
        &mut old,
        &[&|f: &mut ModelFile| {
            f.blocks[0].params.clear();
            f.blocks[0].equations = lines("1", " + 1");
        }],
    );
    went_on(&mut new);
    steps(&mut new, 1);
    assert!((x(&new) + 4.11f64.sqrt()).abs() < 1e-12, "{}", x(&new));
    // A new run starts where its text says.
    new.restart().unwrap();
    assert!(x(&new) > 0.0);
}
