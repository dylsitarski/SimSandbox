//! A package's program running beside SimSandbox (ADR 0126 point 4):
//! started only to compute, spoken to over its own input and output.
//!
//! The exchange, for a helper in any language, is in
//! `docs/guides/writing-plugins.md`: one line of JSON each way, then
//! frames of numbers.

use crate::host::{Call, Function, Sizes, State};
use crate::limits;
use crate::programs::Package;
use process_wrap::std::{ChildWrapper, CommandWrap};
use serde_json::{json, Value};
use simsandbox_core::reading;
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, ChildStdout, Stdio};
use std::sync::atomic::{
    AtomicBool, AtomicU64,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, String>;

/// The exchange this version speaks.
const EXCHANGE: u32 = 1;

/// How long a program may take to start, in seconds.
const STARTING: f64 = 60.0;

/// How long one that is no longer needed may take to end.
const ENDING: Duration = Duration::from_secs(2);

/// How long one that no block uses is kept for the next.
const KEPT: Duration = Duration::from_secs(60);

/// How many lines a program printed are kept, and shown with a failure.
const PRINTED: usize = 200;
const SHOWN: usize = 12;

fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A program and what the thread that watches it needs.
struct Watched {
    child: Mutex<Box<dyn ChildWrapper>>,
    /// When the call running now began, in milliseconds since the first
    /// was looked at, plus 1; 0 if none runs.
    began: AtomicU64,
    /// How long it may take, in milliseconds; 0 for no limit.
    allowed: AtomicU64,
    /// [`limits::stops`] when it began.
    stops: AtomicU64,
    /// Why it was ended from here.
    why: Mutex<Option<String>>,
}

fn now() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

impl Watched {
    fn begin(&self, allowed: f64) {
        self.stops.store(limits::stops(), Relaxed);
        self.allowed.store((allowed * 1000.0) as u64, Relaxed);
        self.began.store(now(), Relaxed);
    }

    fn end(&self) {
        self.began.store(0, Relaxed);
    }

    /// End it and what it started, if the call running now is to stop.
    fn look(&self) {
        let began = self.began.load(Relaxed);
        if began == 0 {
            return;
        }
        let passed = now().saturating_sub(began);
        limits::seen((passed as f64 / limits::TICK.as_millis() as f64) as u32);
        let allowed = self.allowed.load(Relaxed);
        let why = if self.stops.load(Relaxed) != limits::stops() {
            "stopped".to_string()
        } else if allowed > 0 && passed > allowed {
            format!(
                "took longer than {} s and was stopped",
                allowed as f64 / 1000.0
            )
        } else {
            return;
        };
        *lock(&self.why) = Some(why);
        let _ = lock(&self.child).start_kill();
        self.end();
    }
}

/// The programs running.
static RUNNING: Mutex<Vec<Weak<Watched>>> = Mutex::new(Vec::new());

fn running() -> Vec<Arc<Watched>> {
    let mut all = lock(&RUNNING);
    all.retain(|w| w.strong_count() > 0);
    all.iter().filter_map(Weak::upgrade).collect()
}

/// Have `w` looked at every tenth of a second for as long as it is there.
fn watch(w: &Arc<Watched>) {
    static LOOKING: OnceLock<()> = OnceLock::new();
    lock(&RUNNING).push(Arc::downgrade(w));
    LOOKING.get_or_init(|| {
        let look = || loop {
            std::thread::sleep(limits::TICK);
            for w in running() {
                w.look();
            }
            let unused = long_idle();
            if !unused.is_empty() {
                // Each may take a while to go.
                std::thread::spawn(move || drop(unused));
            }
        };
        let named = std::thread::Builder::new().name("programs".into());
        // Without it a program that hangs cannot be stopped.
        named
            .spawn(look)
            .expect("the thread that watches programs starts");
    });
}

/// The folder programs run in, each in one of its own; removed by
/// [`end_idle`].
fn temporary() -> PathBuf {
    std::env::temp_dir().join(format!("simsandbox-programs-{}", std::process::id()))
}

/// A program running.
struct Process {
    watched: Arc<Watched>,
    /// `None` once it is to end.
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    /// Its plugin's.
    label: String,
    printed: Arc<Mutex<VecDeque<String>>>,
    /// Whether all it will print is there.
    all_printed: Arc<AtomicBool>,
    folder: PathBuf,
    functions: Vec<String>,
    /// A frame as it is put together or read.
    frame: Vec<u8>,
}

impl Drop for Process {
    fn drop(&mut self) {
        self.watched.end();
        // The end of its input tells it to go.
        self.stdin = None;
        let mut child = lock(&self.watched.child);
        let asked = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if asked.elapsed() < ENDING => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                _ => break,
            }
        }
        // And with it whatever it started.
        let _ = child.start_kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// What every program printed, newest last, and how many lines there were.
static ALL_PRINTED: Mutex<(u64, VecDeque<Line>)> = Mutex::new((0, VecDeque::new()));

/// How many of those are kept.
const ALL: usize = 2000;

/// A line a program printed.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Its plugin's name and version.
    pub package: String,
    pub text: String,
}

/// How many lines programs have printed.
pub fn lines_printed() -> u64 {
    lock(&ALL_PRINTED).0
}

/// The newest lines programs printed, for the app to show.
pub fn printed() -> Vec<Line> {
    lock(&ALL_PRINTED).1.iter().cloned().collect()
}

/// Forget them.
pub fn forget_printed() {
    lock(&ALL_PRINTED).1.clear();
}

fn keep(package: &str, printed: &Mutex<VecDeque<String>>, line: &[u8]) {
    let line = &line[..line.len().min(1000)];
    let text = String::from_utf8_lossy(line).trim_end().to_string();
    {
        let mut all = lock(&ALL_PRINTED);
        all.0 += 1;
        if all.1.len() == ALL {
            all.1.pop_front();
        }
        all.1.push_back(Line {
            package: package.into(),
            text: text.clone(),
        });
    }
    let mut p = lock(printed);
    if p.len() == PRINTED {
        p.pop_front();
    }
    p.push_back(text);
}

/// Read a line of at most a megabyte, without its end; `None` at the end.
fn line(from: &mut impl BufRead) -> std::io::Result<Option<Vec<u8>>> {
    let mut l = Vec::new();
    if from.take(1 << 20).read_until(b'\n', &mut l)? == 0 {
        return Ok(None);
    }
    while matches!(l.last(), Some(b'\n' | b'\r')) {
        l.pop();
    }
    Ok(Some(l))
}

impl Process {
    fn start(package: &Package, program: &Path, block: &str, n: Sizes) -> Result<Self> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let folder = temporary().join(COUNT.fetch_add(1, Relaxed).to_string());
        // Left by another process of this number that crashed.
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let mut command = CommandWrap::with_new(program, |c| {
            for a in &package.process.args {
                let own = package.folder.join(a);
                let inside = !a.is_empty() && Path::new(a).is_relative() && own.is_file();
                match inside {
                    true => c.arg(own),
                    false => c.arg(a),
                };
            }
            c.current_dir(&folder)
                .env("SIMSANDBOX_PACKAGE", &package.folder)
                // Written there they would change the package, which is
                // allowed by what it holds.
                .env("PYTHONDONTWRITEBYTECODE", "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
        });
        // So that what it starts ends with it.
        #[cfg(unix)]
        command.wrap(process_wrap::std::ProcessGroup::leader());
        #[cfg(windows)]
        command.wrap(process_wrap::std::JobObject);
        let mut child = command.spawn().map_err(|e| {
            let _ = std::fs::remove_dir_all(&folder);
            format!("{} does not start: {e}", program.display())
        })?;
        let (stdin, stdout, stderr) = (
            child.stdin().take(),
            child.stdout().take(),
            child.stderr().take(),
        );
        let (Some(stdin), Some(stdout), Some(stderr)) = (stdin, stdout, stderr) else {
            return Err("the program's input and output are not there".into());
        };
        let printed = Arc::<Mutex<VecDeque<String>>>::default();
        let all_printed = Arc::<AtomicBool>::default();
        let (to, end) = (Arc::clone(&printed), Arc::clone(&all_printed));
        let label = package.label.clone();
        std::thread::spawn(move || {
            let mut from = BufReader::new(stderr);
            while let Ok(Some(l)) = line(&mut from) {
                keep(&label, &to, &l);
            }
            end.store(true, Release);
        });
        let watched = Arc::new(Watched {
            child: Mutex::new(child),
            began: AtomicU64::new(0),
            allowed: AtomicU64::new(0),
            stops: AtomicU64::new(0),
            why: Mutex::new(None),
        });
        watch(&watched);
        let mut p = Self {
            watched,
            stdin: Some(stdin),
            stdout: BufReader::new(stdout),
            label: package.label.clone(),
            printed,
            all_printed,
            folder,
            functions: Vec::new(),
            frame: Vec::new(),
        };
        p.greet(block, n)
            .map_err(|e| format!("{}: {e}", program.display()))?;
        Ok(p)
    }

    /// Say what is wanted and hear what it has.
    fn greet(&mut self, block: &str, n: Sizes) -> Result<()> {
        let hello = json!({"simsandbox": EXCHANGE, "block": block,
            "sizes": {"p": n.p, "u": n.u, "x": n.x, "y": n.y}});
        self.watched.begin(STARTING);
        let sent = self.send(format!("{hello}\n").as_bytes());
        // What it prints before it listens is not meant for us.
        let said = sent.and_then(|()| loop {
            match line(&mut self.stdout)? {
                None => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                Some(l) => match serde_json::from_slice::<Value>(&l) {
                    Ok(v) if v.get("simsandbox").is_some() => return Ok(v),
                    _ => keep(&self.label, &self.printed, &l),
                },
            }
        });
        self.watched.end();
        let said = match said {
            Ok(v) => v,
            Err(_) => return Err(self.broke()),
        };
        if said["simsandbox"] != json!(EXCHANGE) {
            return Err(format!(
                "speaks exchange {}, not {EXCHANGE}: it needs the helper of this SimSandbox",
                said["simsandbox"]
            ));
        }
        let functions = said["functions"].as_array().into_iter().flatten();
        self.functions = functions
            .filter_map(|f| f.as_str().map(str::to_string))
            .collect();
        Ok(())
    }

    fn send(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        let Some(to) = &mut self.stdin else {
            return Err(std::io::ErrorKind::BrokenPipe.into());
        };
        to.write_all(bytes)?;
        to.flush()
    }

    /// Why it no longer answers.
    fn broke(&mut self) -> String {
        let why = lock(&self.watched.why).take();
        // What it printed last may still be on its way.
        let asked = Instant::now();
        let mut left = None;
        while asked.elapsed() < Duration::from_secs(1) {
            left = left.or_else(|| lock(&self.watched.child).try_wait().ok().flatten());
            if left.is_some() && self.all_printed.load(Acquire) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let why = why.unwrap_or_else(|| match left {
            Some(status) => format!("ended by itself ({status})"),
            None => "no longer answers".into(),
        });
        self.with_printed(why)
    }

    fn with_printed(&self, why: String) -> String {
        let p = lock(&self.printed);
        let last: Vec<&str> = p.iter().rev().take(SHOWN).map(String::as_str).collect();
        match last.is_empty() {
            true => why,
            false => {
                let last: Vec<&str> = last.into_iter().rev().collect();
                format!("{why}; it printed last:\n  {}", last.join("\n  "))
            }
        }
    }

    /// One call: the outer error ends the process, the inner is the
    /// block's own.
    fn call(
        &mut self,
        f: Function,
        c: &mut Call,
        n: Sizes,
        after: &mut Vec<f64>,
        allowed: f64,
    ) -> Result<Result<()>> {
        let x: &[f64] = match &c.x {
            State::Read(x) => x,
            State::Changed(x) => x,
        };
        let mut frame = std::mem::take(&mut self.frame);
        frame.clear();
        frame.extend((f as u32 + 1).to_le_bytes());
        frame.extend(0u32.to_le_bytes());
        frame.extend((8 * (4 + n.p + n.u + n.x) as u64).to_le_bytes());
        frame.extend(c.t.to_le_bytes());
        frame.extend(c.dt.to_le_bytes());
        frame.extend(c.step.to_le_bytes());
        frame.extend(c.stream.to_le_bytes());
        // Inputs are not known before the run starts, as in a module.
        let unknown = vec![f64::NAN; if f == Function::Init { n.u } else { 0 }];
        let u = if f == Function::Init { &unknown } else { c.u };
        let none = vec![0.0; n.x - x.len().min(n.x)];
        for list in [c.p, u, x, &none] {
            frame.extend(list.iter().flat_map(|v| v.to_le_bytes()));
        }
        self.watched.begin(allowed);
        let answered = self
            .send(&frame)
            .and_then(|()| {
                let mut head = [0; 16];
                self.stdout.read_exact(&mut head)?;
                Ok(head)
            })
            .map_err(|_| ());
        let wanted = match f {
            Function::Init => n.x,
            Function::Rhs => n.x,
            Function::Step => n.x + n.y,
            _ => n.y,
        };
        let word = |b: &[u8]| b.iter().rev().fold(0u64, |w, b| w << 8 | u64::from(*b));
        let read = answered.and_then(|head| {
            let (status, bytes) = (word(&head[..4]), word(&head[8..]));
            let good = match status {
                0 => bytes == 8 * wanted as u64,
                1 => bytes <= 1 << 16,
                _ => false,
            };
            if !good {
                return Ok(Err((status, bytes)));
            }
            frame.resize(bytes as usize, 0);
            self.stdout.read_exact(&mut frame).map_err(|_| ())?;
            Ok(Ok(status))
        });
        self.watched.end();
        let result = match read {
            Err(()) => Err(self.broke()),
            Ok(Err((0, bytes))) => {
                Err(self.with_printed(format!("gave {} numbers where {wanted} are due", bytes / 8)))
            }
            Ok(Err(_)) => Err(self.with_printed(
                "answered what is no answer: does something print to its output beside the \
                 helper?"
                    .into(),
            )),
            Ok(Ok(1)) => Ok(Err(String::from_utf8_lossy(&frame).into_owned())),
            Ok(Ok(_)) => {
                let mut values = frame.as_chunks::<8>().0.iter().map(|b| {
                    let v = f64::from_le_bytes(*b);
                    // The bits of a NaN may differ between machines.
                    if v.is_nan() {
                        f64::NAN
                    } else {
                        v
                    }
                });
                let mut take = |list: &mut [f64]| {
                    list.iter_mut().zip(&mut values).for_each(|(a, v)| *a = v);
                };
                match (f, &mut c.x) {
                    (Function::Rhs, _) => take(c.dx),
                    (Function::Init | Function::Step, State::Changed(x)) => take(x),
                    _ => take(c.y),
                }
                after.clear();
                after.extend(values);
                Ok(Ok(()))
            }
        };
        self.frame = frame;
        result
    }
}

/// What a program is kept for when a block is done with it: the same
/// program and files, for the same block.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    program: PathBuf,
    folder: PathBuf,
    contents: String,
    block: String,
    sizes: [usize; 4],
}

/// Programs running that no block uses, and since when.
type Idle = HashMap<Key, Vec<(Instant, Process)>>;

fn idle() -> &'static Mutex<Idle> {
    static IDLE: OnceLock<Mutex<Idle>> = OnceLock::new();
    IDLE.get_or_init(Mutex::default)
}

/// Those no block has used for a minute.
fn long_idle() -> Vec<Process> {
    let mut all = lock(idle());
    let mut long = Vec::new();
    for kept in all.values_mut() {
        while kept.first().is_some_and(|(t, _)| t.elapsed() > KEPT) {
            long.push(kept.remove(0).1);
        }
    }
    all.retain(|_, kept| !kept.is_empty());
    long
}

/// End the programs no block uses, and remove the folders they ran in: for
/// a program of ours about to end.
pub fn end_idle() {
    let all = std::mem::take(&mut *lock(idle()));
    // Each waits for its own to go.
    std::thread::scope(|s| {
        for (_, p) in all.into_values().flatten() {
            s.spawn(move || drop(p));
        }
    });
    let _ = std::fs::remove_dir(temporary());
}

/// End every program, also those at work, as the app closes.
pub fn end_all() {
    for w in running() {
        *lock(&w.why) = Some("stopped".into());
        let mut child = lock(&w.child);
        let _ = child.start_kill();
        let _ = child.wait();
    }
    end_idle();
    let _ = std::fs::remove_dir_all(temporary());
}

thread_local! {
    static FRESH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Blocks built in `f` each have a process started for them and kept for
/// no other, to find one that remembers what it does not say.
pub fn fresh<T>(f: impl FnOnce() -> T) -> T {
    let was = FRESH.replace(true);
    let r = f();
    FRESH.set(was);
    r
}

/// What a step gave besides the state: the outputs at its end, for the
/// call that asks for them next.
#[derive(Default)]
struct After {
    at: Vec<u64>,
    y: Vec<f64>,
}

/// A block's program: started when the block first computes on a thread
/// that runs models ([`reading::is_computing`]), not when it is built.
pub struct Program {
    package: Arc<Package>,
    /// The block's name in its model, and its type's in the package.
    name: String,
    block: String,
    /// The functions its kind of block needs.
    needed: Vec<Function>,
    sizes: Sizes,
    fresh: bool,
    running: Mutex<Running>,
    after: Mutex<After>,
    /// Whether the outputs of the last step are all there is to them.
    stepped: AtomicBool,
}

#[derive(Default)]
struct Running {
    /// What the block has computed with since it started.
    key: Option<Key>,
    /// `None` until it computes, and once it ended.
    process: Option<Process>,
    /// It starts again, so it takes the package as it is now.
    starts: bool,
}

impl Running {
    /// Keep its process for another block.
    fn give_back(&mut self, fresh: bool) {
        let (Some(p), Some(key), false) = (self.process.take(), &self.key, fresh) else {
            return;
        };
        let most = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
        let mut idle = lock(idle());
        let kept = idle.entry(key.clone()).or_default();
        let left = if kept.len() < most {
            kept.push((Instant::now(), p));
            None
        } else {
            Some(p)
        };
        drop(idle);
        drop(left);
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let fresh = self.fresh;
        let running = self.running.get_mut();
        running
            .unwrap_or_else(PoisonError::into_inner)
            .give_back(fresh);
    }
}

/// The values a call's outputs depend on, by their bits.
fn bits(t: f64, lists: [&[f64]; 3]) -> Vec<u64> {
    std::iter::once(t)
        .chain(lists.into_iter().flatten().copied())
        .map(f64::to_bits)
        .collect()
}

impl Program {
    /// The program of `package` for its block `block`.
    pub fn new(
        package: Arc<Package>,
        (name, block): (&str, &str),
        n: Sizes,
        needed: Vec<Function>,
    ) -> Self {
        Self {
            package,
            name: name.into(),
            block: block.into(),
            needed,
            sizes: n,
            fresh: FRESH.get(),
            running: Mutex::default(),
            after: Mutex::default(),
            stepped: AtomicBool::new(false),
        }
    }

    /// Start it, unless it runs.
    pub fn start(&self) -> Result<()> {
        self.ready(&mut lock(&self.running))
    }

    /// The block starts again: with the package as it is then.
    pub fn starts(&self) {
        lock(&self.running).starts = true;
        self.stepped.store(false, Relaxed);
    }

    /// Whether it may not start here: this thread only looks at models.
    pub fn is_looked_at(&self) -> bool {
        !reading::is_computing() && lock(&self.running).key.is_none()
    }

    /// Have a process that is the package's as it is, and allowed.
    fn ready(&self, r: &mut Running) -> Result<()> {
        // Started again where programs may not start, it keeps the one it has.
        if r.process.is_some() && !(r.starts && reading::is_computing()) {
            return Ok(());
        }
        let program = self.package.permitted().inspect_err(|why| {
            let p = &self.package;
            reading::note_unavailable(&p.label, &p.folder, why, &self.name);
        })?;
        let n = self.sizes;
        let key = Key {
            program,
            folder: self.package.folder.clone(),
            contents: self.package.contents()?,
            block: self.block.clone(),
            sizes: [n.p, n.u, n.x, n.y],
        };
        if r.key.as_ref() != Some(&key) {
            if r.key.is_some() && !r.starts {
                return Err(format!(
                    "{} changed since this run started: restart to run it as it is now",
                    self.package.label
                ));
            }
            r.give_back(self.fresh);
            r.key = Some(key.clone());
        }
        if r.process.is_none() {
            r.process = Some(self.obtain(&key)?);
        }
        r.starts = false;
        Ok(())
    }

    fn obtain(&self, key: &Key) -> Result<Process> {
        let kept = match self.fresh {
            true => None,
            false => lock(idle()).get_mut(key).and_then(Vec::pop),
        };
        // One may have ended while it waited.
        let there = kept
            .map(|(_, p)| p)
            .filter(|p| matches!(lock(&p.watched.child).try_wait(), Ok(None)));
        if let Some(p) = there {
            lock(&p.printed).clear();
            return Ok(p);
        }
        let p = Process::start(&self.package, &key.program, &self.block, self.sizes)?;
        for f in &self.needed {
            if !p.functions.iter().any(|n| n == f.name()) {
                return Err(format!(
                    "the program has no function '{}_{}'",
                    self.block,
                    f.name()
                ));
            }
        }
        Ok(p)
    }

    /// Call `BLOCK_function`; an error is why it failed, in its own words
    /// if it said.
    pub fn call(&self, f: Function, c: &mut Call) -> Result<()> {
        let mut after = lock(&self.after);
        if f == Function::Outputs && self.stepped.swap(false, Relaxed) {
            let x: &[f64] = match &c.x {
                State::Read(x) => x,
                State::Changed(x) => x,
            };
            if after.at == bits(c.t, [c.p, c.u, x]) && after.y.len() == c.y.len() {
                c.y.copy_from_slice(&after.y);
                return Ok(());
            }
        }
        let mut running = lock(&self.running);
        // If the last ended, it kept nothing, so another goes on.
        self.ready(&mut running)?;
        let p = running.process.as_mut().expect("it is ready");
        let named = |e: String| format!("{}_{}: {e}", self.block, f.name());
        let allowed = limits::allowed_program(self.package.process.seconds_per_call);
        match p.call(f, c, self.sizes, &mut after.y, allowed) {
            Err(e) => {
                running.process = None;
                Err(named(e))
            }
            Ok(Err(e)) => Err(e),
            Ok(Ok(())) => {
                if f == Function::Step {
                    let x: &[f64] = match &c.x {
                        State::Read(x) => x,
                        State::Changed(x) => x,
                    };
                    after.at = bits(c.t + c.dt, [c.p, c.u, x]);
                    self.stepped.store(true, Relaxed);
                }
                Ok(())
            }
        }
    }
}
