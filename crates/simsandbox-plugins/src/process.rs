//! A package's program running beside SimSandbox (ADR 0126 point 4):
//! started only to compute, spoken to over its own input and output.
//!
//! The exchange, for a helper in any language, is in
//! `docs/guides/writing-plugins.md`: one line of JSON each way, then
//! frames of numbers.

use crate::host::{Call, Function, Sizes, State};
use crate::limits;
use crate::notes::{hash, Noted, Notes, Place};
use crate::programs::Package;
use process_wrap::std::{ChildWrapper, CommandWrap};
use serde_json::{json, Value};
use simsandbox_core::reading;
use std::collections::{BTreeMap, HashMap, VecDeque};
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

const NO_ANSWER: &str = "answered what is no answer: does something print to its output beside \
     the helper?";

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
        // Or since its calls began to be made again.
        let since = lock(&BACK).map(|b| b.since.elapsed().as_millis() as u64);
        let shown = since.unwrap_or(passed);
        limits::seen((shown as f64 / limits::TICK.as_millis() as f64) as u32);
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

/// What the programs started here said their numbers may depend on, by
/// their plugin: names and versions.
static REPORTED: Mutex<BTreeMap<String, BTreeMap<String, String>>> = Mutex::new(BTreeMap::new());

/// The versions the program of the plugin `label`, its name and version,
/// said it runs, if it was started.
pub fn versions(label: &str) -> Option<BTreeMap<String, String>> {
    lock(&REPORTED).get(label).cloned()
}

/// A call that passes and gives bytes, by its number in the exchange.
#[derive(Clone, Copy)]
enum Ask {
    Save = 5,
    Restore = 6,
}

/// The most a program may hand over to be saved.
const SAVED: u64 = 1 << 30;

fn word(b: &[u8]) -> u64 {
    b.iter().rev().fold(0u64, |w, b| w << 8 | u64::from(*b))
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
        let runs = said["runs"].as_object().into_iter().flatten();
        let runs: BTreeMap<String, String> = runs
            .map(|(n, v)| (n.clone(), v.as_str().map_or(v.to_string(), str::to_string)))
            .collect();
        lock(&REPORTED).insert(self.label.clone(), runs);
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

    /// One call that passes and gives bytes, as [`Process::call`].
    fn ask(&mut self, what: Ask, bytes: &[u8], allowed: f64) -> Result<Result<Vec<u8>>> {
        let mut frame = Vec::with_capacity(16 + bytes.len());
        frame.extend((what as u32).to_le_bytes());
        frame.extend(0u32.to_le_bytes());
        frame.extend((bytes.len() as u64).to_le_bytes());
        frame.extend(bytes);
        self.watched.begin(allowed);
        let answered = self.send(&frame).and_then(|()| {
            let mut head = [0; 16];
            self.stdout.read_exact(&mut head)?;
            let (status, size) = (word(&head[..4]), word(&head[8..]));
            let most = match (status, what) {
                (0, Ask::Save) => SAVED,
                (0, Ask::Restore) => 0,
                _ => 1 << 16,
            };
            if status > 1 || size > most {
                return Ok(Err((status, size)));
            }
            let mut answer = Vec::new();
            (&mut self.stdout).take(size).read_to_end(&mut answer)?;
            match answer.len() as u64 == size {
                true => Ok(Ok((status, answer))),
                false => Err(std::io::ErrorKind::UnexpectedEof.into()),
            }
        });
        self.watched.end();
        match answered {
            Err(_) => Err(self.broke()),
            Ok(Err((0, size))) if size > SAVED => {
                Err(format!("gave {size} bytes, and may give {SAVED}"))
            }
            Ok(Err(_)) => Err(self.with_printed(NO_ANSWER.into())),
            Ok(Ok((0, answer))) => Ok(Ok(answer)),
            Ok(Ok((_, why))) => Ok(Err(String::from_utf8_lossy(&why).into_owned())),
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
        let x = c.x.read();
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
            Ok(Err(_)) => Err(self.with_printed(NO_ANSWER.into())),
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

/// What a block's program keeps beside its states (ADR 0126 point 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keeps {
    Nothing,
    /// Something it hands over in `BLOCK_save` and takes in `BLOCK_restore`.
    Saved,
    /// Something it cannot: it is started again and given the same calls.
    /// Its answers are then the same, if it is `exact` on this machine.
    Replayed {
        exact: bool,
    },
}

/// A block's program: started when the block first computes on a thread
/// that runs models ([`reading::is_computing`]), not when it is built.
pub struct Program {
    package: Arc<Package>,
    /// The block's name in its model, and its type's in the package.
    name: String,
    block: String,
    /// The functions its kind of block needs.
    needed: Vec<&'static str>,
    sizes: Sizes,
    keeps: Keeps,
    /// No other block had its process or gets it.
    own: bool,
    running: Arc<Mutex<Running>>,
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
    /// Whether the process was called since it started.
    called: bool,
    /// It starts again, so it takes the package as it is now.
    starts: bool,
    /// The parameters `init` was given.
    began: Vec<f64>,
    kept: Kept,
}

/// Where a block is that keeps more than its states.
#[derive(Default)]
enum Kept {
    /// Nothing, or its `init` was not called yet.
    #[default]
    No,
    Saved {
        /// What the process is to be given before its next call.
        give: Option<Vec<u8>>,
    },
    Replayed {
        notes: Arc<Noting>,
        /// After which call the process is, if known.
        at: Option<Place>,
        /// After which the block is; `None` where they are no longer noted.
        wanted: Option<Place>,
    },
    /// Why it is no longer known.
    Lost(String),
}

/// A block's calls, which the block that takes its place notes on.
struct Noting {
    id: u64,
    notes: Mutex<Notes>,
}

/// Those there are, each with the block that has the process.
type Blocks = HashMap<u64, (Weak<Noting>, Weak<Mutex<Running>>)>;

fn noting() -> MutexGuard<'static, Blocks> {
    static ALL: OnceLock<Mutex<Blocks>> = OnceLock::new();
    lock(ALL.get_or_init(Mutex::default))
}

fn noted(notes: Notes, by: &Arc<Mutex<Running>>) -> Arc<Noting> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let n = Arc::new(Noting {
        id: COUNT.fetch_add(1, Relaxed),
        notes: Mutex::new(notes),
    });
    let mut all = noting();
    all.retain(|_, (n, _)| n.strong_count() > 0);
    all.insert(n.id, (Arc::downgrade(&n), Arc::downgrade(by)));
    n
}

/// What [`Program::save`] gives, by its first byte: nothing, as it has not
/// started; the program's own bytes; a place in calls noted here; or those
/// calls themselves, to take elsewhere ([`carried`]).
mod saved {
    pub const NOTHING: u8 = 0;
    pub const BYTES: u8 = 1;
    pub const PLACE: u8 = 2;
    pub const CALLS: u8 = 3;
}

fn words(bytes: &[u8]) -> Vec<u64> {
    let all = bytes.as_chunks::<8>().0.iter();
    all.map(|b| u64::from_le_bytes(*b)).collect()
}

fn with_words(first: u8, words: &[u64]) -> Vec<u8> {
    let mut b = Vec::with_capacity(1 + 8 * words.len());
    b.push(first);
    b.extend(words.iter().flat_map(|w| w.to_le_bytes()));
    b
}

/// The calls a saved memory names a place in, and that place.
fn place_in(memory: &[u8]) -> Option<(u64, Place)> {
    let (saved::PLACE, rest) = memory.split_first().map(|(f, r)| (*f, r))? else {
        return None;
    };
    let [id, branch, count] = words(rest)[..] else {
        return None;
    };
    (rest.len() == 24).then_some((
        id,
        Place {
            branch: branch as usize,
            count: count as usize,
        },
    ))
}

const GONE: &str = "the calls noted to take it back are no longer there";

/// `memory`, what a program's block saved, as it can be put in a file or
/// taken to a block of another run: with the calls it names, if any.
pub fn carried(memory: &[u8]) -> Result<Vec<u8>> {
    let Some((id, at)) = place_in(memory) else {
        return Ok(memory.to_vec());
    };
    let there = noting().get(&id).and_then(|(n, _)| n.upgrade());
    let n = there.ok_or(GONE)?;
    let notes = lock(&n.notes);
    match notes.has(at) {
        true => Ok(with_words(saved::CALLS, &notes.up_to(at))),
        false => Err(GONE.into()),
    }
}

/// A program a block had, kept for the block that takes its place.
pub struct Held {
    _running: Arc<Mutex<Running>>,
}

/// Keep the program a saved memory names, if it names one, until another
/// block was given it: the run goes on in another model.
pub fn held(memory: &[u8]) -> Option<Held> {
    let (id, _) = place_in(memory)?;
    let by = noting().get(&id).and_then(|(_, r)| r.upgrade())?;
    Some(Held { _running: by })
}

/// A program being taken back to an earlier time: how many calls of how
/// many were made again, and since when.
#[derive(Clone, Copy)]
struct GoingBack {
    done: usize,
    of: usize,
    since: Instant,
}

static BACK: Mutex<Option<GoingBack>> = Mutex::new(None);

/// How far a program is that is being taken back to an earlier time, by
/// making its calls again: how many of how many were made.
pub fn going_back() -> Option<(usize, usize)> {
    lock(&BACK).map(|b| (b.done, b.of))
}

struct Back;

impl Drop for Back {
    fn drop(&mut self) {
        *lock(&BACK) = None;
    }
}

impl Running {
    /// Keep its process for another block.
    fn give_back(&mut self, own: bool) {
        let (Some(p), Some(key), false) = (self.process.take(), &self.key, own) else {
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
        if !self.own {
            lock(&self.running).give_back(false);
        }
    }
}

/// The values a call's outputs depend on, by their bits.
fn bits(t: f64, lists: [&[f64]; 3]) -> Vec<u64> {
    std::iter::once(t)
        .chain(lists.into_iter().flatten().copied())
        .map(f64::to_bits)
        .collect()
}

/// How many numbers of a noted call come before its lists: which function,
/// the time, the step's length and number, and the random stream.
const BEFORE: usize = 5;

/// What a call passes, as it is noted.
fn passed(f: Function, c: &Call, n: Sizes) -> Vec<u64> {
    let mut all = vec![f as u64, c.t.to_bits(), c.dt.to_bits(), c.step, c.stream];
    for (list, n) in [(c.p, n.p), (c.u, n.u), (c.x.read(), n.x)] {
        let there = list.iter().map(|v| v.to_bits());
        all.extend(there.chain(std::iter::repeat(0)).take(n));
    }
    all
}

/// An answer's hash where it says that the call failed.
const FAILED: u64 = 1;

impl Program {
    /// The program of `package` for its block `block`.
    pub fn new(
        package: Arc<Package>,
        (name, block): (&str, &str),
        n: Sizes,
        needed: &[Function],
        keeps: Keeps,
    ) -> Self {
        let mut needed: Vec<&str> = needed.iter().map(|f| f.name()).collect();
        if keeps == Keeps::Saved {
            needed.extend(["save", "restore"]);
        }
        Self {
            package,
            name: name.into(),
            block: block.into(),
            needed,
            sizes: n,
            keeps,
            own: FRESH.get() || keeps != Keeps::Nothing,
            running: Arc::default(),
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
        if reading::is_computing() {
            return false;
        }
        let r = lock(&self.running);
        // One that keeps more starts afresh, which it cannot here.
        r.key.is_none() || (self.keeps != Keeps::Nothing && r.starts)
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
            r.give_back(self.own);
            r.key = Some(key.clone());
        }
        if self.keeps != Keeps::Nothing && r.starts {
            r.kept = Kept::No;
            if r.called {
                r.process = None;
            }
        }
        if r.process.is_none() {
            r.process = Some(self.obtain(&key)?);
            r.called = false;
        }
        r.starts = false;
        Ok(())
    }

    fn obtain(&self, key: &Key) -> Result<Process> {
        let kept = match self.own {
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
            if !p.functions.iter().any(|n| n == f) {
                return Err(format!("the program has no function '{}_{f}'", self.block));
            }
        }
        Ok(p)
    }

    fn named(&self, function: &str, e: &str) -> String {
        format!("{}_{function}: {e}", self.block)
    }

    fn allowed(&self) -> f64 {
        limits::allowed_program(self.package.process.seconds_per_call)
    }

    /// Call `BLOCK_function`; an error is why it failed, in its own words
    /// if it said.
    pub fn call(&self, f: Function, c: &mut Call) -> Result<()> {
        let mut after = lock(&self.after);
        if f == Function::Outputs && self.stepped.swap(false, Relaxed) {
            let x = c.x.read();
            if after.at == bits(c.t, [c.p, c.u, x]) && after.y.len() == c.y.len() {
                c.y.copy_from_slice(&after.y);
                return Ok(());
            }
        }
        let mut running = lock(&self.running);
        let r = &mut *running;
        if self.keeps != Keeps::Nothing && f != Function::Init {
            self.put_back(r)?;
        }
        // If the last ended, it kept nothing, so another goes on.
        self.ready(r)?;
        let noted = matches!(self.keeps, Keeps::Replayed { .. }).then(|| passed(f, c, self.sizes));
        let p = r.process.as_mut().expect("it is ready");
        r.called = true;
        let called = p.call(f, c, self.sizes, &mut after.y, self.allowed());
        let answer = match &called {
            Err(_) => None,
            Ok(Err(_)) => Some(FAILED),
            Ok(Ok(())) => noted.is_some().then(|| hash(&p.frame)),
        };
        if f == Function::Init && self.keeps != Keeps::Nothing {
            self.began(r, c.p);
        }
        if called.is_err() {
            r.process = None;
        }
        match &mut r.kept {
            kept @ Kept::Saved { .. } if called.is_err() => {
                *kept = Kept::Lost("what it kept was lost as its last call did not end".into());
            }
            Kept::Replayed { notes, at, wanted } => {
                *at = None;
                if let (Some(from), Some(answer), Some(passed)) = (*wanted, answer, &noted) {
                    match lock(&notes.notes).note(from, passed, answer) {
                        Noted::At(place) => (*at, *wanted) = (Some(place), Some(place)),
                        Noted::Full => *wanted = None,
                        Noted::Differs => return Err(self.named(f.name(), DIFFERS)),
                    }
                }
            }
            _ => {}
        }
        match called {
            Err(e) => Err(self.named(f.name(), &e)),
            Ok(Err(e)) => Err(e),
            Ok(Ok(())) => {
                if f == Function::Step {
                    after.at = bits(c.t + c.dt, [c.p, c.u, c.x.read()]);
                    self.stepped.store(true, Relaxed);
                }
                Ok(())
            }
        }
    }

    /// `init` was called, with `p`: what it keeps begins.
    fn began(&self, r: &mut Running, p: &[f64]) {
        r.began = p.to_vec();
        r.kept = match self.keeps {
            Keeps::Nothing => Kept::No,
            Keeps::Saved => Kept::Saved { give: None },
            Keeps::Replayed { exact } => {
                let notes = Notes::new(self.passes(), exact);
                let start = Place {
                    branch: 0,
                    count: 0,
                };
                Kept::Replayed {
                    notes: noted(notes, &self.running),
                    at: None,
                    wanted: Some(start),
                }
            }
        };
    }

    /// How many numbers a call passes.
    fn passes(&self) -> usize {
        BEFORE + self.sizes.p + self.sizes.u + self.sizes.x
    }

    /// Have the process keep what the block kept where it is now.
    fn put_back(&self, r: &mut Running) -> Result<()> {
        let give = match &mut r.kept {
            Kept::No => {
                return Err("it was not started with this run: restart".into());
            }
            Kept::Lost(why) => return Err(format!("{why}; restart, or rewind")),
            Kept::Saved { give: None } => return Ok(()),
            Kept::Saved { give } => give.take(),
            Kept::Replayed { at, wanted, .. } => {
                if r.process.is_some() && at == wanted {
                    return Ok(());
                }
                None
            }
        };
        let Some(bytes) = give else {
            return self.replay(r);
        };
        let given = self.give(r, &bytes);
        if let Err(e) = &given {
            r.kept = Kept::Lost(format!("what it kept was not put back ({e})"));
        }
        given
    }

    fn give(&self, r: &mut Running, bytes: &[u8]) -> Result<()> {
        let again = r.process.is_none();
        self.ready(r)?;
        let (n, allowed) = (self.sizes, self.allowed());
        let process = r.process.as_mut().expect("it is ready");
        let mut done = Ok(Ok(Vec::new()));
        if again {
            let mut x = vec![0.0; n.x];
            let mut c = Call {
                t: 0.0,
                dt: 0.0,
                step: 0,
                stream: 0,
                p: &r.began,
                u: &[],
                x: State::Changed(&mut x),
                dx: &mut [],
                y: &mut [],
            };
            let started = process.call(Function::Init, &mut c, n, &mut Vec::new(), allowed);
            done = started.map(|d| d.map(|()| Vec::new()));
        }
        r.called = true;
        if let Ok(Ok(_)) = done {
            done = process.ask(Ask::Restore, bytes, allowed);
        }
        if done.is_err() {
            r.process = None;
        }
        done.and_then(|d| d)
            .map(drop)
            .map_err(|e| self.named("restore", &e))
    }

    /// Start it again and make the calls that led to where the block is.
    fn replay(&self, r: &mut Running) -> Result<()> {
        let Kept::Replayed {
            notes,
            wanted: Some(wanted),
            ..
        } = &r.kept
        else {
            return Err(format!("{FULL}; restart, or rewind"));
        };
        let (notes, wanted) = (Arc::clone(notes), *wanted);
        let began = Instant::now();
        let stops = limits::stops();
        let _back = Back;
        let back = |done| {
            *lock(&BACK) = Some(GoingBack {
                done,
                of: wanted.count,
                since: began,
            });
        };
        back(0);
        r.process = None;
        self.ready(r)?;
        r.called = true;
        let n = self.sizes;
        let process = r.process.as_mut().expect("it is ready");
        let (mut y, mut after, mut differ) = (vec![0.0; n.y], Vec::new(), 0);
        for k in 0..wanted.count {
            if limits::stops() != stops {
                r.process = None;
                return Err("going back to where it was: stopped".into());
            }
            let seconds = began.elapsed().as_secs_f64();
            limits::seen((seconds / limits::TICK.as_secs_f64()) as u32);
            back(k);
            let (words, first, exact) = {
                let notes = lock(&notes.notes);
                let Some((words, first)) = notes.call(wanted, k) else {
                    return Err(GONE.into());
                };
                (words.to_vec(), first, notes.exact)
            };
            let f = Function::ALL[words[0] as usize % Function::ALL.len()];
            let lists: Vec<f64> = words[BEFORE..].iter().map(|w| f64::from_bits(*w)).collect();
            let (p, rest) = lists.split_at(n.p);
            let (u, x) = rest.split_at(n.u);
            let mut x = x.to_vec();
            let mut c = Call {
                t: f64::from_bits(words[1]),
                dt: f64::from_bits(words[2]),
                step: words[3],
                stream: words[4],
                p,
                u,
                x: State::Changed(&mut x),
                dx: &mut [],
                y: &mut y,
            };
            let called = process.call(f, &mut c, n, &mut after, self.allowed());
            let answer = match called {
                Err(e) => {
                    r.process = None;
                    return Err(format!(
                        "going back to where it was: {}",
                        self.named(f.name(), &e)
                    ));
                }
                Ok(Err(_)) => FAILED,
                Ok(Ok(())) => hash(&process.frame),
            };
            if answer != first {
                differ += 1;
                if exact {
                    r.process = None;
                    return Err(format!(
                        "going back to where it was: call {} of {}, {}",
                        k + 1,
                        wanted.count,
                        self.named(f.name(), DIFFERS)
                    ));
                }
            }
        }
        if differ > 0 {
            let said = format!(
                "{}: given its {} calls again, it answered {differ} otherwise than the first time",
                self.name, wanted.count
            );
            keep(&process.label, &process.printed, said.as_bytes());
        }
        if let Kept::Replayed { at, .. } = &mut r.kept {
            *at = Some(wanted);
        }
        Ok(())
    }

    /// What the block keeps beside its states now.
    pub fn save(&self) -> Result<Vec<u8>> {
        let mut running = lock(&self.running);
        let r = &mut *running;
        let process = match (&r.kept, &mut r.process) {
            (Kept::No, _) => return Ok(vec![saved::NOTHING]),
            (Kept::Lost(why), _) => return Err(why.clone()),
            (Kept::Replayed { wanted: None, .. }, _) => return Err(FULL.into()),
            (
                Kept::Replayed {
                    notes,
                    wanted: Some(w),
                    ..
                },
                _,
            ) => {
                let place = [notes.id, w.branch as u64, w.count as u64];
                return Ok(with_words(saved::PLACE, &place));
            }
            (Kept::Saved { give: Some(b) }, _) => {
                return Ok([&[saved::BYTES], &b[..]].concat());
            }
            (Kept::Saved { .. }, None) => return Err("its program ended".into()),
            (Kept::Saved { .. }, Some(p)) => p,
        };
        let given = process.ask(Ask::Save, &[], self.allowed());
        if given.is_err() {
            r.process = None;
        }
        match given.and_then(|g| g) {
            Ok(b) => Ok([&[saved::BYTES], &b[..]].concat()),
            Err(e) => {
                // It could not be taken back to here, so it does not go on.
                let e = self.named("save", &e);
                r.kept = Kept::Lost(format!("what it keeps was not saved ({e})"));
                Err(e)
            }
        }
    }

    /// Be where [`Program::save`] was called, this block's or another's.
    /// The program is taken there as it is next called.
    pub fn restore(&self, memory: &[u8]) -> Result<()> {
        self.stepped.store(false, Relaxed);
        let put = self.restored(memory);
        if let Err(e) = &put {
            lock(&self.running).kept = Kept::Lost(format!("what it kept is not known ({e})"));
        }
        put
    }

    fn restored(&self, memory: &[u8]) -> Result<()> {
        let (kind, rest) = memory.split_first().ok_or("nothing was saved")?;
        let mut running = lock(&self.running);
        let r = &mut *running;
        match (*kind, self.keeps) {
            (saved::NOTHING, _) => r.kept = Kept::No,
            (saved::BYTES, Keeps::Saved) => {
                // Only looked at, it did not start.
                if !matches!(r.kept, Kept::No) {
                    r.kept = Kept::Saved {
                        give: Some(rest.to_vec()),
                    };
                }
            }
            (saved::CALLS, Keeps::Replayed { .. }) => {
                let (notes, place) = Notes::of(self.passes(), words(rest))
                    .ok_or("the calls noted are not this block's")?;
                r.kept = Kept::Replayed {
                    notes: noted(notes, &self.running),
                    at: None,
                    wanted: Some(place),
                };
            }
            (saved::PLACE, Keeps::Replayed { .. }) => {
                let (id, place) = place_in(memory).ok_or("it is not what was saved")?;
                if let Kept::Replayed { notes, wanted, .. } = &mut r.kept {
                    if notes.id == id {
                        if !lock(&notes.notes).has(place) {
                            return Err(GONE.into());
                        }
                        *wanted = Some(place);
                        return Ok(());
                    }
                }
                let key = r.key.clone();
                drop(running);
                let (notes, process, at) = self.taken_over(id, key.as_ref())?;
                if !lock(&notes.notes).has(place) {
                    return Err(GONE.into());
                }
                let mut running = lock(&self.running);
                running.called = true;
                // Its own, which did nothing yet, goes.
                let _unused = std::mem::replace(&mut running.process, process);
                running.kept = Kept::Replayed {
                    notes,
                    at,
                    wanted: Some(place),
                };
            }
            _ => return Err("it is not what was saved".into()),
        }
        Ok(())
    }

    /// The calls of the block this one takes the place of, and its process,
    /// if it is of the same program.
    #[allow(clippy::type_complexity)]
    fn taken_over(
        &self,
        id: u64,
        key: Option<&Key>,
    ) -> Result<(Arc<Noting>, Option<Process>, Option<Place>)> {
        let there = noting()
            .get(&id)
            .and_then(|(n, r)| Some((n.upgrade()?, r.upgrade())));
        let (notes, by) = there.ok_or(GONE)?;
        let (mut process, mut at) = (None, None);
        if let Some(by) = by {
            let mut by = lock(&by);
            if by.key.as_ref() == key {
                process = by.process.take();
            }
            if let (Some(_), Kept::Replayed { at: then, .. }) = (&process, &mut by.kept) {
                at = then.take();
            }
        }
        if let Some((_, r)) = noting().get_mut(&id) {
            *r = Arc::downgrade(&self.running);
        }
        Ok((notes, process, at))
    }

    /// How many bytes its noted calls take, to be at most `most`.
    pub fn beside(&self, most: usize) -> usize {
        match &lock(&self.running).kept {
            Kept::Replayed { notes, .. } => {
                let mut n = lock(&notes.notes);
                n.most = most;
                n.bytes()
            }
            _ => 0,
        }
    }
}

const DIFFERS: &str = "gave other numbers than the first time it was given the same calls: it is \
     not exact here, so its plugin.json is to say \"exactness\": \"approximate\"";

const FULL: &str = "where it is is not known, as the calls made since it started take more \
     memory than the recording may";
