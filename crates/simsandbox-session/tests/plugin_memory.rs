//! Plugins' programs that keep more than their states (ADR 0126 step 3),
//! and what run files record of models that are not exact. They need
//! Python, with or without numpy.

use serde_json::{json, Value};
use simsandbox_core::reading::{self, Context};
use simsandbox_plugins::{limits, PYTHON_MODULE};
use simsandbox_session::examples::registry;
use simsandbox_session::renames::Renames;
use simsandbox_session::run::run_with;
use simsandbox_session::runs::{self, RunFile};
use simsandbox_session::session::Replayed;
use simsandbox_session::Session;
use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock};

/// A model `m.ssbx.json` in a folder of its own, of one block `it` of a
/// package made by `code`, which keeps something as `memory` says. Every
/// process started, and every step made, leaves a letter in `log`.
fn model(name: &str, memory: Option<&str>, code: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("plugin-memory")
        .join(name);
    let _ = std::fs::remove_dir_all(&folder);
    let p = folder.join("p");
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("simsandbox_plugin.py"), PYTHON_MODULE).unwrap();
    let log = folder.join("log").display().to_string();
    let code = format!(
        "from simsandbox_plugin import run
def log(what):
  with open({log:?}, 'a') as f: f.write(what)
log('P')
{code}
run()
"
    );
    std::fs::write(p.join("b.py"), code).unwrap();
    let mut m = json!({"format": 1, "name": name, "version": "1", "summary": "Made for a test.",
        "license": "MIT", "blocks": {"b": {"summary": "Counts.",
            "inputs": [{"name": "u"}],
            "outputs": [{"name": "y"}], "states": ["clock"], "exactness": "here",
            "method": {"name": "own", "speed": "realtime", "accuracy": "qualitative"}}},
        "code": {"contract": 1,
            "process": {"program": "python3", "args": ["b.py"], "needs": "Python"}}});
    if let Some(k) = memory {
        m["blocks"]["b"]["memory"] = json!(k);
    }
    std::fs::write(p.join("plugin.json"), m.to_string()).unwrap();
    let m = json!({"format": 1, "plugins": {"p": "p"}, "run": {"dt": 0.1, "t_end": 2},
        "controls": {"recorder": {"every": 5}},
        "blocks": [{"name": "push", "type": "input.value", "params": {"y": 1}},
                   {"name": "it", "type": "p.b"}],
        "connections": [{"from": "push.y", "to": "it.u"}]});
    let file = folder.join("m.ssbx.json");
    std::fs::write(&file, m.to_string()).unwrap();
    file
}

/// What it gives depends on every step before, and no state shows it.
const HIDDEN: &str = "
total = 0.0
def b_init(c): pass
def b_step(c):
  global total
  log('s')
  total = 0.9 * total + c.u[0] * (1 + c.step)
  c.x[0] += c.dt
def b_outputs(c): c.y[0] = total
";

const HANDED: &str = "
import pickle
def b_save(): return pickle.dumps(total)
def b_restore(data):
  global total
  total = pickle.loads(data)
";

/// Stopping plugins stops all of them: the test that does is alone.
static STOPS: RwLock<()> = RwLock::new(());

/// Run `f` as for a model saved in `file`'s folder that is to be run, its
/// package allowed.
fn computing<T>(file: &Path, f: impl FnOnce() -> T) -> T {
    let _others = STOPS.read().unwrap_or_else(PoisonError::into_inner);
    allowed(file, f)
}

fn allowed<T>(file: &Path, f: impl FnOnce() -> T) -> T {
    let folder = file.parent().unwrap();
    let context = Context::open(Some(folder), &[]).with_programs(true, &[folder.join("p")]);
    reading::with(context, f)
}

fn session(file: &Path) -> Session {
    let text = std::fs::read_to_string(file).unwrap();
    Session::load("m", &text, &registry()).unwrap()
}

fn y(s: &Session) -> u64 {
    s.outputs_of("it")[0].1.to_bits()
}

/// The values of `it.y` by hand, after `n` steps, with `push.y` what
/// `push` says.
fn by_hand(n: u64, push: impl Fn(u64) -> f64) -> u64 {
    let step = |total: f64, k| 0.9 * total + push(k) * (1 + k) as f64;
    (0..n).fold(0.0, step).to_bits()
}

/// How many processes started and how many steps were made, since asked
/// last.
fn logged(file: &Path) -> (usize, usize) {
    let log = file.with_file_name("log");
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    std::fs::write(&log, "").unwrap();
    let n = |c| text.matches(c).count();
    (n('P'), n('s'))
}

/// One of each kind: its package's `memory`, and its code.
fn kinds() -> [(&'static str, String); 2] {
    [
        ("saved", format!("{HIDDEN}{HANDED}")),
        ("replayed", HIDDEN.into()),
    ]
}

#[test]
fn a_rewind_takes_back_what_it_keeps() {
    for (kind, code) in kinds() {
        let file = model(&format!("rewind-{kind}"), Some(kind), &code);
        computing(&file, || {
            let mut s = session(&file);
            s.run_until(2.0).unwrap();
            assert_eq!(y(&s), by_hand(20, |_| 1.0), "{kind}");
            assert_eq!(logged(&file).1, 20, "{kind}");
            // Going back does nothing until it runs on.
            for t in [1.5, 1.0, 0.5] {
                s.rewind_to(t + 0.01);
                assert!((s.time() - t).abs() < 1e-9, "{kind}: {}", s.time());
            }
            assert_eq!(logged(&file), (0, 0), "{kind}");
            assert_eq!(y(&s), by_hand(5, |_| 1.0), "{kind}");
            s.run_until(2.0).unwrap();
            assert_eq!(y(&s), by_hand(20, |_| 1.0), "{kind}");
            let again = if kind == "saved" { (0, 15) } else { (1, 20) };
            assert_eq!(logged(&file), again, "{kind}");
            // On another way, and from the start.
            s.rewind_to(1.0 + 0.01);
            s.set_param_key("push.y", 3.0).unwrap();
            s.run_until(2.0).unwrap();
            let pushed = |k| if k < 10 { 1.0 } else { 3.0 };
            assert_eq!(y(&s), by_hand(20, pushed), "{kind}");
            s.rewind_to(1.5 + 0.01);
            s.run_until(2.0).unwrap();
            assert_eq!(y(&s), by_hand(20, pushed), "{kind}");
            s.restart().unwrap();
            s.run_until(1.0).unwrap();
            assert_eq!(y(&s), by_hand(10, |_| 3.0), "{kind}");
        });
    }
}

/// A run goes on through an edit that leaves the block alone, and the run
/// file from there replays to the same bits.
#[test]
fn an_edit_and_its_run_file_keep_it() {
    for (kind, code) in kinds() {
        let file = model(&format!("edit-{kind}"), Some(kind), &code);
        computing(&file, || {
            let text = std::fs::read_to_string(&file).unwrap();
            let mut old = session(&file);
            old.run_until(1.0).unwrap();
            let seen = old.file.clone();
            let mut m: Value = serde_json::from_str(&text).unwrap();
            m["blocks"].as_array_mut().unwrap().push(
                json!({"name": "more", "type": "eq.equations", "equations": ["input y", "z = 2*y"]}),
            );
            m["connections"]
                .as_array_mut()
                .unwrap()
                .push(json!({"from": "it.y", "to": "more.y"}));
            std::fs::write(&file, m.to_string()).unwrap();
            let mut new = session(&file);
            let passed = old.pass_on(&seen, Renames::default()).unwrap();
            logged(&file);
            // As in the app, the old one is gone by then.
            drop(old);
            new.take_over(passed);
            assert!((new.time() - 1.0).abs() < 1e-9, "{:?}", new.take_became());
            assert_eq!(y(&new), by_hand(10, |_| 1.0), "{kind}");
            new.run_until(2.0).unwrap();
            assert_eq!(y(&new), by_hand(20, |_| 1.0), "{kind}");
            // Nothing was made again, and no other process started.
            assert_eq!(logged(&file), (0, 10), "{kind}");
            new.rewind_to(1.5 + 0.01);
            assert!((new.time() - 1.5).abs() < 1e-9);
            new.run_until(2.0).unwrap();
            assert_eq!(y(&new), by_hand(20, |_| 1.0), "{kind}");

            let run = new.run_file("m.ssbx.json", "r", "", "").unwrap();
            drop(new);
            let at = file.with_file_name("m.r.run.json");
            std::fs::write(&at, run.to_json()).unwrap();
            let r = runs::model_and_track(&at.to_string_lossy(), None, &registry()).unwrap();
            assert_eq!(r.warnings, [""; 0]);
            let got = run_with(&r.text, &registry(), None, None, r.recorded).unwrap();
            let o = got.outputs.iter().find(|o| o.name == "it.y").unwrap();
            assert_eq!(o.values.last().unwrap().to_bits(), by_hand(20, |_| 1.0));
            assert!(
                got.notes.iter().any(|n| n.contains("bit for bit")),
                "{kind}: {:?}",
                got.notes
            );
        });
    }
}

/// `plugin test` starts it again and finds what it does not hand over.
#[test]
fn its_test_finds_what_is_not_kept() {
    let test = |file: &Path| {
        let p = file.with_file_name("p");
        let r = computing(file, || simsandbox_session::plugins::test(&p, &registry()));
        let e = &r["blocks"]["b"]["errors"];
        e.as_array()
            .unwrap()
            .iter()
            .map(|e| e["message"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    };
    for (kind, code) in kinds() {
        assert_eq!(test(&model(&format!("good-{kind}"), Some(kind), &code)), "");
    }
    let forgets = "def b_save(): return b''\ndef b_restore(data): pass";
    let said = test(&model(
        "forgets",
        Some("saved"),
        &format!("{HIDDEN}{forgets}"),
    ));
    assert!(
        said.contains("what its save gives must be all it keeps"),
        "{said}"
    );
    let said = test(&model("hides", None, HIDDEN));
    assert!(said.contains("\"saved\" or \"replayed\""), "{said}");
    // Not the same when started again.
    let clock = HIDDEN.replace("total = 0.0", "import time\ntotal = time.time()");
    let said = test(&model("clock", Some("replayed"), &clock));
    assert!(said.contains("given the same calls"), "{said}");
    let said = test(&model("no-save", Some("saved"), HIDDEN));
    assert!(said.contains("has no function 'b_save'"), "{said}");
}

/// What cannot be put back stops the run, and the rest of it is there.
#[test]
fn what_goes_wrong_is_said() {
    // Other numbers each time it starts, against what it says.
    let clock = HIDDEN.replace("total = 0.0", "import time\ntotal = time.time()");
    let file = model("not-here", Some("replayed"), &clock);
    computing(&file, || {
        let mut s = session(&file);
        s.run_until(1.0).unwrap();
        s.rewind_to(0.5 + 0.01);
        let e = s.step().unwrap_err().to_string();
        assert!(e.contains("going back to where it was"), "{e}");
        assert!(e.contains("it is not exact here"), "{e}");
        // So it says, and it runs on, from about there.
        let path = file.with_file_name("p").join("plugin.json");
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, text.replace("\"here\"", "\"approximate\"")).unwrap();
        let mut s = session(&file);
        s.run_until(1.0).unwrap();
        s.rewind_to(0.5 + 0.01);
        s.run_until(1.0).unwrap();
        let printed = simsandbox_plugins::process::printed();
        assert!(
            (printed.iter())
                .any(|l| l.package == "not-here 1"
                    && l.text.contains("otherwise than the first time")),
            "{printed:?}"
        );
    });
    let bad = [
        ("raises", "def b_save(): return 1 / 0", "ZeroDivisionError"),
        (
            "number",
            "def b_save(): return 7",
            "b_save returned int, not bytes",
        ),
        (
            "dies",
            "import os\ndef b_save(): os._exit(3)",
            "ended by itself",
        ),
    ];
    for (name, save, said) in bad {
        let code = format!("{HIDDEN}{HANDED}{save}\n");
        let file = model(&format!("save-{name}"), Some("saved"), &code);
        let e = computing(&file, || {
            let mut s = session(&file);
            s.run_until(1.0).unwrap_err().to_string()
        });
        assert!(e.contains("what it keeps was not saved"), "{name}: {e}");
        assert!(e.contains(said), "{name}: {e}");
    }
}

/// One that ends by itself: what it kept is lost, until the run is taken
/// back to where it was saved; one that is replayed goes on by itself.
#[test]
fn one_that_ends_goes_on_from_what_is_known() {
    for (kind, code) in kinds() {
        let code = code.replace(
            "  log('s')\n",
            "  log('s')
  import os
  if c.step == 12 and not os.path.exists(DIED):
    open(DIED, 'w').close(); os._exit(3)
",
        );
        let file = model(&format!("ends-{kind}"), Some(kind), "");
        let died = file.with_file_name("died").display().to_string();
        let b = file.with_file_name("p").join("b.py");
        let text = std::fs::read_to_string(&b).unwrap();
        let text = text.replace("\nrun()\n", &format!("\nDIED = {died:?}\n{code}\nrun()\n"));
        std::fs::write(&b, text).unwrap();
        computing(&file, || {
            let mut s = session(&file);
            let e = s.run_until(2.0).unwrap_err().to_string();
            assert!(e.contains("ended by itself"), "{kind}: {e}");
            if kind == "saved" {
                let e = s.step().unwrap_err().to_string();
                assert!(e.contains("lost"), "{e}");
                assert!(e.contains("restart, or rewind"), "{e}");
                s.rewind_to(1.0 + 0.01);
            }
            s.run_until(2.0).unwrap();
            assert_eq!(y(&s), by_hand(20, |_| 1.0), "{kind}");
        });
    }
}

/// Making the calls again takes as long as they did, is shown and can be
/// stopped; asked again, it starts over.
#[test]
fn going_back_is_shown_and_can_be_stopped() {
    let slow = HIDDEN.replace("log('s')", "log('s'); import time; time.sleep(0.05)");
    let file = model("slow", Some("replayed"), &slow);
    let _alone = STOPS.write().unwrap_or_else(PoisonError::into_inner);
    allowed(&file, || {
        let mut s = session(&file);
        s.run_until(2.0).unwrap();
        s.rewind_to(1.5 + 0.01);
        let seen = std::thread::spawn(|| {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while std::time::Instant::now() < until {
                let back = simsandbox_plugins::process::going_back();
                if back.is_some() && limits::running().is_some_and(|t| t > 0.3) {
                    limits::stop();
                    return back;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            None
        });
        let e = s.step().unwrap_err().to_string();
        let (_, of) = seen.join().unwrap().expect("it was seen");
        // The start, and two calls a step at most.
        assert!((16..=32).contains(&of), "{of}");
        assert!(e.contains("stopped"), "{e}");
        s.run_until(2.0).unwrap();
        assert_eq!(y(&s), by_hand(20, |_| 1.0));
    });
}

/// What is noted is counted in the recording's memory, and past that the
/// run goes on and is taken back to where that still can be.
#[test]
fn the_calls_noted_keep_to_the_memory_there_is() {
    let file = model("memory", Some("replayed"), HIDDEN);
    computing(&file, || {
        let mut s = session(&file);
        // 8 numbers a call: 64 bytes, a call or two a step.
        s.set_memory_budget(4.0 * 0.004);
        s.run_until(1.0).unwrap();
        let held = |s: &Session| s.memory_use().parts[0].1;
        assert!(held(&s) > 10 * 64, "{}", held(&s));
        s.run_until(10.0).unwrap();
        assert_eq!(y(&s), by_hand(100, |_| 1.0));
        let (_, last) = s.history_range();
        assert!(last > 0.5 && last < 9.0, "{last}");
        s.rewind_to(9.0 + 0.01);
        assert!((s.time() - last).abs() < 1e-9);
        s.run_until(10.0).unwrap();
        assert_eq!(y(&s), by_hand(100, |_| 1.0));
    });
}

/// A model that is not exact says in its run file where it ended, and a
/// replay how far from there it ends; an exact one says nothing.
#[test]
fn a_run_file_says_where_it_ended() {
    let file = model("ended", Some("replayed"), HIDDEN);
    let run = computing(&file, || {
        let mut s = session(&file);
        assert!(s.run_file("m", "r", "", "").unwrap().ended.is_none());
        s.run_until(1.0).unwrap();
        s.run_file("m.ssbx.json", "r", "", "").unwrap()
    });
    let v: Value = serde_json::from_str(&run.to_json()).unwrap();
    let e = &v["ended"];
    assert_eq!(e["exactness"], "here");
    assert_eq!(e["system"], std::env::consts::OS);
    assert!(e["programs"]["ended 1"]["python"].is_string(), "{e}");
    assert_eq!(e["outputs"]["push.y"], 1.0);
    assert_eq!(
        e["outputs"]["it.y"].as_f64().unwrap().to_bits(),
        by_hand(10, |_| 1.0)
    );
    assert_eq!(RunFile::from_json(&run.to_json()).unwrap(), run);

    let text = run
        .apply_to(
            &simsandbox_file::ModelFile::from_json(&std::fs::read_to_string(&file).unwrap())
                .unwrap()
                .0,
        )
        .to_json();
    let notes = |run: &RunFile, t_end, dt| {
        let r = computing(&file, || {
            run_with(&text, &registry(), t_end, dt, Replayed::from(run))
        });
        r.unwrap().notes.join("\n")
    };
    let said = notes(&run, None, None);
    assert!(said.contains("at t = 1, bit for bit"), "{said}");
    let said = notes(&run, Some(0.5), None);
    assert!(said.contains("the replay ended at t = 0.5"), "{said}");
    assert!(!notes(&run, None, Some(0.05)).contains("recorded"));
    // As on another machine.
    let mut other = run.clone();
    let end = other.ended.as_mut().unwrap();
    end.system = "elsewhere".into();
    end.outputs.get_mut("it.y").unwrap().0 *= 1.0 + 1e-9;
    let said = notes(&other, None, None);
    for part in [
        "in 1 of 2 outputs",
        "furthest off is it.y",
        "1.0e-9",
        "on elsewhere",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    // In a session, as the app replays it: said once, and not of a run
    // that was changed.
    computing(&file, || {
        let mut s = Session::load("m", &text, &registry()).unwrap();
        s.replay(Replayed::from(&other)).unwrap();
        s.run_until(0.9).unwrap();
        assert!(s.take_compared().is_none());
        s.run_until(1.5).unwrap();
        assert!(!s.take_compared().unwrap().same);
        assert!(s.take_compared().is_none());
        s.replay(Replayed::from(&other)).unwrap();
        s.run_until(0.5).unwrap();
        s.set_param_key("push.y", 2.0).unwrap();
        s.run_until(1.5).unwrap();
        assert!(s.take_compared().is_none());
    });
    let exact = json!({"format": 1, "blocks": [{"name": "push", "type": "input.value"}]});
    let mut s = Session::load("m", &exact.to_string(), &registry()).unwrap();
    s.run_until(1.0).unwrap();
    assert!(s.run_file("m", "", "", "").unwrap().ended.is_none());
}
