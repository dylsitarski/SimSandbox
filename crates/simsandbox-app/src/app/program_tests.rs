//! Plugins' programs in the window (ADR 0126 step 2): asked about,
//! allowed, run on the simulation's thread, and edited. They need Python.

use super::*;
use simsandbox_file::ModelFile;
use simsandbox_plugins::{programs, PYTHON_MODULE};
use simsandbox_session::diagram::Edit;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// One at a time, as they share the answers, which are kept in a folder of
/// the tests' own; a model in Python whose block `it` is x + 1 each step
/// of 0.1, with `more` in its module.
fn model(name: &str, more: &str) -> (MutexGuard<'static, ()>, PathBuf) {
    static ONE: Mutex<()> = Mutex::new(());
    let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let at = std::env::temp_dir().join(format!("simsandbox-app-programs-{}", std::process::id()));
    programs::keep_settings_in(at.join("settings"));
    let folder = at.join(name);
    let p = folder.join("p");
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("simsandbox_plugin.py"), PYTHON_MODULE).unwrap();
    let code = format!(
        "from simsandbox_plugin import run\n\
         print('started', flush=True)\n\
         def b_init(c): pass\n\
         def b_outputs(c): c.y[0] = c.x[0]\n\
         def b_step(c): c.x[0] += 1\n\
         {more}\n\
         run()\n"
    );
    std::fs::write(p.join("b.py"), code).unwrap();
    let m = serde_json::json!({
        "format": 1, "name": name, "version": "1", "summary": "Made for a test.",
        "license": "MIT",
        "code": {"contract": 1,
            "process": {"program": "python3", "args": ["b.py"], "needs": "Python"}},
        "blocks": {"b": {"summary": "Counts.", "outputs": [{"name": "y"}], "states": ["x"],
            "exactness": "here",
            "method": {"name": "own", "speed": "realtime", "accuracy": "qualitative"}}}});
    std::fs::write(p.join("plugin.json"), m.to_string()).unwrap();
    let m = serde_json::json!({"format": 1, "plugins": {"p": "p"}, "run": {"dt": 0.1},
        "controls": {"speed": 5},
        "blocks": [{"name": "it", "type": "p.b"}]});
    let file = folder.join("m.ssbx.json");
    std::fs::write(&file, m.to_string()).unwrap();
    (one, file)
}

fn opened(file: &Path) -> SimApp {
    let mut app = SimApp::new(None, None, None);
    app.open_path(&file.display().to_string());
    assert!(app.error.is_none(), "{:?}", app.error);
    app
}

/// Wait until `done`, following the worker as the window does.
fn until(app: &mut SimApp, what: &str, done: impl Fn(&SimApp) -> bool) {
    let began = Instant::now();
    while !done(app) {
        assert!(
            began.elapsed() < Duration::from_secs(30),
            "{what}: {:?} {:?}",
            app.error,
            app.diagram.problem()
        );
        std::thread::sleep(Duration::from_millis(5));
        app.poll(&egui::Context::default());
    }
}

fn time(app: &SimApp) -> f64 {
    app.session.as_ref().unwrap().status().time
}

/// What block `name` gives now.
fn given(s: &Session, name: &str) -> f64 {
    s.outputs_of(name)[0].1
}

/// The time, and what the block counted, once paused.
fn paused(app: &SimApp) -> (f64, f64) {
    let live = app.session.as_ref().unwrap();
    live.set_running(false);
    live.call(|s, _| (s.time(), given(s, "it"))).unwrap()
}

fn strip(app: &mut SimApp) -> Option<String> {
    app.asks_about_programs()
        .then(|| tests::painted(app, |a, ui| a.programs_strip(ui)))
}

#[test]
fn a_program_is_asked_about_and_runs_once_allowed() {
    let (_one, file) = model("asked", "");
    let mut app = opened(&file);
    let said = strip(&mut app).expect("it asks");
    for part in ["asked 1 runs a program", "python", "for it", "runs as you"] {
        assert!(said.contains(part), "{part}: {said}");
    }
    // Its files can be looked at; it is open, and Run says why it waits.
    tests::press_text(&mut app, "Look at its files", |a, ui| a.programs_strip(ui));
    let files = app.programs.looking.as_ref().unwrap();
    assert_eq!(files.open.as_ref().unwrap().0, "plugin.json");
    app.session.as_ref().unwrap().set_running(true);
    until(&mut app, "it says why", |a| a.error.is_some());
    assert!(app.error.take().unwrap().contains("is not allowed to run"));
    assert_eq!(time(&app), 0.0);
    // Changed since it was asked about, that is not what is allowed.
    let b = file.with_file_name("p").join("b.py");
    let code = std::fs::read_to_string(&b).unwrap();
    std::fs::write(&b, format!("{code}\n# More.\n")).unwrap();
    app.allow_program(0);
    assert!(strip(&mut app).is_some());
    // Allowed, it starts and runs on by itself.
    tests::press_text(&mut app, "Allow", |a, ui| a.programs_strip(ui));
    until(&mut app, "it runs", |a| time(a) > 0.5);
    assert!(strip(&mut app).is_none());
    assert!(app.error.is_none(), "{:?}", app.error);
    let (t, y) = paused(&app);
    assert!((y - 10.0 * t).abs() < 1e-6, "{y} at {t}");
    let printed = simsandbox_plugins::process::printed();
    assert!(printed
        .iter()
        .any(|l| l.package == "asked 1" && l.text == "started"));
    // Once allowed it opens running, without asking; taken back, it asks.
    let mut again = opened(&file);
    assert!(strip(&mut again).is_none());
    let all = programs::allowed().unwrap();
    let mine = all.iter().find(|a| a.package == "asked 1").unwrap();
    programs::take_back(mine).unwrap();
    assert!(strip(&mut opened(&file)).is_some());
}

#[test]
fn an_edit_goes_on_with_the_program_from_where_it_is() {
    let (_one, file) = model("edited", "");
    programs::allow(&file.with_file_name("p"), None, false).unwrap();
    let mut app = opened(&file);
    app.session.as_ref().unwrap().set_running(true);
    until(&mut app, "it runs", |a| time(a) > 0.5);
    let (t, y) = paused(&app);
    app.edit_at(
        simsandbox_session::diagram::Scope::Model,
        Edit::Rename {
            from: "it".into(),
            to: "same".into(),
        },
    );
    until(&mut app, "the edit is taken", |a| {
        a.diagram.document().is_none()
    });
    let live = app.session.as_ref().unwrap();
    let now = live
        .call(move |s, _| {
            let then = s.time();
            s.run_until(t + 1.0)
                .map(|()| (then, s.time(), given(s, "same")))
        })
        .unwrap()
        .unwrap();
    assert!((now.0 - t).abs() < 1e-9, "it starts from {}", now.0);
    assert!((now.2 - y - 10.0 * (now.1 - t)).abs() < 1e-6, "{now:?} {y}");
}

#[test]
fn an_edit_that_needs_a_program_waits_while_the_run_goes_on() {
    let (_one, file) = model("added", "");
    let with: ModelFile = ModelFile::from_json(&std::fs::read_to_string(&file).unwrap())
        .unwrap()
        .0;
    let mut without = with.clone();
    let clock = serde_json::json!({"name": "clock", "type": "eq.equations",
        "equations": ["state s = 0", "ds/dt = 1"]});
    without.blocks = vec![serde_json::from_value(clock).unwrap()];
    std::fs::write(&file, without.to_json()).unwrap();
    let mut app = opened(&file);
    app.session.as_ref().unwrap().set_running(true);
    until(&mut app, "it runs", |a| time(a) > 0.0);
    app.through_diagram(|d, registry, current| {
        d.change_file(
            |f| f.blocks.extend(with.blocks),
            "a block",
            registry,
            current,
        )
    });
    until(&mut app, "it is checked", |a| !a.diagram.checking());
    let waits = app.diagram.document().expect("it waits");
    assert_eq!(waits.missing.len(), 1);
    assert!(app.session.as_ref().unwrap().status().running);
    assert!(strip(&mut app).unwrap().contains("added 1"));
    app.allow_program(0);
    until(&mut app, "it is taken", |a| a.diagram.document().is_none());
    until(&mut app, "the program runs", |a| {
        let live = a.session.as_ref().unwrap();
        live.call(|s, _| given(s, "it")).unwrap() > 2.0
    });
    assert!(strip(&mut app).is_none());
}

#[test]
fn a_program_that_ends_fails_the_step_and_run_starts_another() {
    // The first ends at its fifth step; the next finds the file it left.
    let (_one, file) = model("ends", "");
    let left = file.with_file_name("ended");
    let _ = std::fs::remove_file(&left);
    let more = format!(
        "import os\n\
         def b_step(c):\n    \
             c.x[0] += 1\n    \
             if c.x[0] == 5 and not os.path.exists({left:?}):\n        \
                 open({left:?}, 'w').close()\n        \
                 print('the last words', flush=True)\n        \
                 os._exit(3)\n"
    );
    drop(_one);
    let (_one, file) = model("ends", &more);
    programs::allow(&file.with_file_name("p"), None, false).unwrap();
    let mut app = opened(&file);
    app.session.as_ref().unwrap().set_running(true);
    until(&mut app, "it ends", |a| a.error.is_some());
    let said = app.error.take().unwrap();
    assert!(said.contains("stopped at t"), "{said}");
    assert!(said.contains("the last words"), "{said}");
    assert!(!app.session.as_ref().unwrap().status().running);
    app.session.as_ref().unwrap().set_running(true);
    until(&mut app, "another goes on", |a| time(a) > 1.0);
    assert!(app.error.is_none(), "{:?}", app.error);
}

#[test]
fn a_program_that_does_not_come_back_is_stopped() {
    for (name, hangs) in [
        ("hangs", "import time\ndef b_step(c): time.sleep(600)\n"),
        ("never-starts", "import time\ntime.sleep(600)\n"),
    ] {
        let (_one, file) = model(name, hangs);
        programs::allow(&file.with_file_name("p"), None, false).unwrap();
        let mut app = opened(&file);
        app.session.as_ref().unwrap().set_running(true);
        until(&mut app, "it hangs", |a| {
            let so_far = a.session.as_ref().unwrap().stepping_for();
            so_far > Some(Duration::from_millis(300))
        });
        // "Stop the plugin" is offered while one runs.
        assert!(simsandbox_plugins::limits::running().is_some(), "{name}");
        app.session.as_ref().unwrap().stop_plugin();
        until(&mut app, "it is stopped", |a| a.error.is_some());
        let said = app.error.take().unwrap();
        assert!(said.contains("stopped"), "{said}");
        assert!(!app.session.as_ref().unwrap().status().running);
    }
}

/// One that keeps more than its states is started again to go back, which
/// is said while it lasts; its run file says where it ended (ADR 0126
/// step 3).
#[test]
fn going_back_is_said_and_a_replay_compared() {
    let (_one, file) = model(
        "replayed",
        "import time\n\
         n = 0\n\
         def b_step(c):\n    \
             global n\n    \
             time.sleep(0.1)\n    \
             n += 1\n    \
             c.x[0] = n\n",
    );
    let manifest = file.with_file_name("p").join("plugin.json");
    let text = std::fs::read_to_string(&manifest).unwrap();
    let text = text.replace("\"method\":", "\"memory\":\"replayed\",\"method\":");
    std::fs::write(&manifest, text).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    let text = text.replace("\"speed\":5", "\"speed\":5,\"recorder\":{}");
    std::fs::write(&file, text).unwrap();
    programs::allow(&file.with_file_name("p"), None, false).unwrap();
    let mut app = opened(&file);
    app.session.as_ref().unwrap().set_running(true);
    until(&mut app, "it runs", |a| time(a) > 1.5);
    paused(&app);
    let live = app.session.as_ref().unwrap();
    live.call(|s, _| s.rewind_to(1.01)).unwrap();
    assert!(time(&app) < 1.05, "{}", time(&app));
    live.set_running(true);
    until(&mut app, "it says so", |a| {
        let live = a.session.as_ref().unwrap();
        live.stepping_for() > Some(toolbar::SLOW_STEP)
    });
    let (m, st) = {
        let live = app.session.as_ref().unwrap();
        (live.model(), live.status())
    };
    let said = tests::painted(&mut app, |a, ui| a.run_notes(ui, &m, &st));
    for part in [
        "going back: ",
        "calls of a plugin made again",
        "Stop the plugin",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    until(&mut app, "it goes on", |a| time(a) > 1.3);
    let (t, y) = paused(&app);
    assert!((y - 10.0 * t).abs() < 1e-6, "{y} at {t}");
    assert!(app.error.is_none(), "{:?}", app.error);
    let mut run = app.current_run("r", "").unwrap();
    let end = run.ended.as_mut().unwrap();
    assert_eq!(end.outputs["it.y"].0, y);
    end.outputs.get_mut("it.y").unwrap().0 += 1.0;
    let at = file.with_file_name("m.r.run.json");
    std::fs::write(&at, run.to_json()).unwrap();
    app.open_run(&at);
    app.session.as_ref().unwrap().set_running(true);
    until(&mut app, "it is compared", |a| {
        (a.log.entries().iter()).any(|e| e.text.contains("furthest off is it.y"))
    });
}
