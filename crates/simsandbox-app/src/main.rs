//! `simsandbox-app` — the SimSandbox desktop app (ADR 0008).
//!
//! ```text
//! simsandbox-app [FILE] [--view overview|stage|time|phase|3d|diagram|definitions]   (shows only that view)
//! simsandbox-app [FILE] --select NODE   (selects a canvas node: `car`, `car1/car` inside a used model, `view:1`)
//! simsandbox-app [FILE] --screenshot OUT.ppm [--after SECONDS]
//! ```
//!
//! It opens maximized (F11 toggles full screen); without a file, on the
//! landing page (a new model, a file or an example). `--screenshot` saves
//! the window after `--after` seconds (default 3) and exits; it is for
//! documentation and visual checks, at a fixed size.

mod app;
mod canvas;
mod checking;
mod diagram;
mod dock;
mod live;
mod log;
mod pacing;
mod params;
mod probe_editor;
mod recorder_editor;
mod scene_edit;

use app::{ScreenshotRequest, SimApp};
use eframe::egui;
use std::process::ExitCode;

struct Args {
    path: Option<String>,
    view: Option<String>,
    select: Option<String>,
    screenshot: Option<ScreenshotRequest>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut path = None;
    let mut view = None;
    let mut select = None;
    let mut shot: Option<std::path::PathBuf> = None;
    let mut after = 3.0;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--screenshot" => {
                shot = Some(it.next().ok_or("missing value for --screenshot")?.into())
            }
            "--view" => {
                let v = it.next().ok_or("missing value for --view")?;
                if ![
                    "overview",
                    "stage",
                    "time",
                    "phase",
                    "3d",
                    "diagram",
                    "definitions",
                ]
                .contains(&v.as_str())
                {
                    return Err(format!(
                        "unknown view '{v}' (expected overview, stage, time, phase, 3d or diagram)"
                    ));
                }
                view = Some(v.clone());
            }
            "--select" => {
                select = Some(it.next().ok_or("missing value for --select")?.clone());
            }
            "--after" => {
                let v = it.next().ok_or("missing value for --after")?;
                after = v
                    .parse()
                    .map_err(|_| format!("invalid number '{v}' for --after"))?;
            }
            "--version" | "-V" => {
                println!("simsandbox-app {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            flag if flag.starts_with("--") => return Err(format!("unknown flag '{flag}'")),
            file => path = Some(file.to_string()),
        }
    }
    Ok(Args {
        path,
        view,
        select,
        screenshot: shot.map(|path| ScreenshotRequest { path, after }),
    })
}

/// The app, shared with the windows of popped-out tabs, which draw it
/// on their own (ADR 0054).
struct Shared(std::sync::Arc<std::sync::Mutex<SimApp>>);

/// Where the app keeps its memory budget between launches (ADR 0062
/// step 5), in eframe's storage.
const MEMORY_KEY: &str = "memory_budget_mb";

/// Where it keeps the folders models may read (ADR 0092), one a line.
const READ_KEY: &str = "allowed_read";

impl eframe::App for Shared {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let mut app = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        eframe::App::ui(&mut *app, ui, frame);
    }

    /// Only the app's settings are kept, not egui's own state.
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let app = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        storage.set_string(MEMORY_KEY, app.memory_budget().to_string());
        let folders = app.allowed_read().iter();
        let folders: Vec<String> = folders.map(|f| f.display().to_string()).collect();
        storage.set_string(READ_KEY, folders.join("\n"));
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args = match parse(&args) {
        Ok(v) => v,
        Err(e) => {
            eprintln!(
                "error: {e}\nusage: simsandbox-app [FILE] [--view overview|stage|time|phase|3d|diagram|definitions] [--select NODE] [--screenshot OUT.ppm [--after SECONDS]]"
            );
            return ExitCode::FAILURE;
        }
    };
    // Typed equations' native code is built where a Rust toolchain is
    // found (ADR 0089); `SIMSANDBOX_NATIVE=off` turns it off.
    simsandbox_compiled::native::set_mode(simsandbox_compiled::native::Mode::Build);
    // A plugin's call may take as long as it needs on the simulation's
    // thread, where it can be stopped, but not hold up this one (ADR 0123
    // point 9).
    use simsandbox_plugins::limits;
    if std::env::var_os(limits::TIME_VARIABLE).is_none() {
        limits::set_time(0.0);
    }
    limits::cap_this_thread(limits::SECONDS);
    limits::cap_views(limits::VIEW_SECONDS);
    // Maximized once it shows (`SimApp`), not when created: on Windows a
    // window created maximized keeps drawing at this size until resized.
    let viewport = egui::ViewportBuilder::default()
        .with_title("SimSandbox")
        .with_inner_size([1100.0, 700.0])
        .with_drag_and_drop(true);
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport,
        // The window opens maximized each time; only settings are kept.
        persist_window: false,
        ..Default::default()
    };
    let result = eframe::run_native(
        "SimSandbox",
        options,
        Box::new(move |cc| {
            // Meshes on the GPU (ADR 0086); without it they draw with
            // egui's painter.
            if let Some(rs) = cc.wgpu_render_state.as_ref() {
                simsandbox_views::gpu::install(rs);
            }
            let mut app = SimApp::new(args.path, args.view.as_deref(), args.screenshot);
            if let Some(node) = &args.select {
                app.select_block(node);
            }
            if let Some(mb) = cc
                .storage
                .and_then(|s| s.get_string(MEMORY_KEY))
                .and_then(|v| v.parse::<f64>().ok())
            {
                app.set_memory_budget(mb);
            }
            if let Some(folders) = cc.storage.and_then(|s| s.get_string(READ_KEY)) {
                let folders = folders.lines().filter(|l| !l.is_empty());
                app.set_allowed_read(&cc.egui_ctx, folders.map(Into::into).collect());
            }
            Ok(Box::new(Shared(app.shared())))
        }),
    );
    // No program of a plugin outlives the window (ADR 0126).
    simsandbox_plugins::process::end_all();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
