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

/// Have `w` looked at every tenth of a second for as long as it is there.
fn watch(w: &Arc<Watched>) {
    static ALL: Mutex<Vec<Weak<Watched>>> = Mutex::new(Vec::new());
    static LOOKING: OnceLock<()> = OnceLock::new();
    lock(&ALL).push(Arc::downgrade(w));
    LOOKING.get_or_init(|| {
        let look = || loop {
            std::thread::sleep(limits::TICK);
            let all: Vec<Arc<Watched>> = {
                let mut all = lock(&ALL);
                all.retain(|w| w.strong_count() > 0);
                all.iter().filter_map(Weak::upgrade).collect()
            };
            for w in all {
                w.look();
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

fn keep(printed: &Mutex<VecDeque<String>>, line: &[u8]) {
    let mut p = lock(printed);
    if p.len() == PRINTED {
        p.pop_front();
    }
    let line = &line[..line.len().min(1000)];
    p.push_back(String::from_utf8_lossy(line).trim_end().to_string());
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
        std::thread::spawn(move || {
            let mut from = BufReader::new(stderr);
            while let Ok(Some(l)) = line(&mut from) {
                keep(&to, &l);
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
                    _ => keep(&self.printed, &l),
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

/// Programs running that no block uses.
fn idle() -> &'static Mutex<HashMap<Key, Vec<Process>>> {
    static IDLE: OnceLock<Mutex<HashMap<Key, Vec<Process>>>> = OnceLock::new();
    IDLE.get_or_init(Mutex::default)
}

/// End the programs no block uses, and remove the folders they ran in: for
/// a program of ours about to end.
pub fn end_idle() {
    let all = std::mem::take(&mut *lock(idle()));
    // Each waits for its own to go.
    std::thread::scope(|s| {
        for p in all.into_values().flatten() {
            s.spawn(move || drop(p));
        }
    });
    let _ = std::fs::remove_dir(temporary());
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

/// A block's program.
pub struct Program {
    package: Arc<Package>,
    key: Key,
    sizes: Sizes,
    fresh: bool,
    process: Mutex<Option<Process>>,
    after: Mutex<After>,
    /// Whether the outputs of the last step are all there is to them.
    stepped: AtomicBool,
}

impl Drop for Program {
    fn drop(&mut self) {
        let process = self
            .process
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(p) = process.take().filter(|_| !self.fresh) else {
            return;
        };
        let most = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
        let mut idle = lock(idle());
        let mine = idle.entry(self.key.clone()).or_default();
        let left = if mine.len() < most {
            mine.push(p);
            None
        } else {
            Some(p)
        };
        drop(idle);
        drop(left);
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
    /// The program of `package` at `program`, started for its block
    /// `block` unless one is there.
    pub fn new(package: Arc<Package>, program: &Path, block: &str, n: Sizes) -> Result<Self> {
        let key = Key {
            program: program.to_path_buf(),
            folder: package.folder.clone(),
            contents: package.contents()?,
            block: block.into(),
            sizes: [n.p, n.u, n.x, n.y],
        };
        let p = Self {
            package,
            key,
            sizes: n,
            fresh: FRESH.get(),
            process: Mutex::new(None),
            after: Mutex::default(),
            stepped: AtomicBool::new(false),
        };
        *lock(&p.process) = Some(p.obtain()?);
        Ok(p)
    }

    fn obtain(&self) -> Result<Process> {
        if !self.fresh {
            let kept = lock(idle()).get_mut(&self.key).and_then(Vec::pop);
            if let Some(p) = kept {
                // One may have ended while it waited.
                let there = matches!(lock(&p.watched.child).try_wait(), Ok(None));
                if there {
                    lock(&p.printed).clear();
                    return Ok(p);
                }
            }
        }
        Process::start(
            &self.package,
            &self.key.program,
            &self.key.block,
            self.sizes,
        )
    }

    pub fn has(&self, f: Function) -> bool {
        let p = lock(&self.process);
        p.as_ref()
            .is_some_and(|p| p.functions.iter().any(|n| n == f.name()))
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
        let mut process = lock(&self.process);
        if process.is_none() {
            // The last ended: it kept nothing, so another goes on.
            *process = Some(self.obtain()?);
        }
        let p = process.as_mut().expect("made above");
        let named = |e: String| format!("{}_{}: {e}", self.key.block, f.name());
        let allowed = limits::allowed_program(self.package.process.seconds_per_call);
        match p.call(f, c, self.sizes, &mut after.y, allowed) {
            Err(e) => {
                *process = None;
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
