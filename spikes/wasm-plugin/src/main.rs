//! `wasm-plugin check|run|render MODEL [OUT]`: what `simsandbox` does, with
//! plugins.

use simsandbox_core::reading;
use simsandbox_session::{describe, render, run, Session};
use std::path::Path;
use wasm_plugin::{registry, view_registry};

fn main() {
    if let Err(e) = go() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn go() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [what, model, rest @ ..] = &args[..] else {
        return Err("wasm-plugin check|run|render MODEL [OUT.png]".into());
    };
    let text = std::fs::read_to_string(model).map_err(|e| format!("{model}: {e}"))?;
    let folder = Path::new(model).parent().filter(|p| *p != Path::new(""));
    reading::opening(Some(folder.unwrap_or(Path::new("."))), || {
        let r = registry();
        match what.as_str() {
            "check" => println!("{:#}", describe::check(&text, &r)),
            "run" => run::run(&text, &r, None, None)?
                .write_csv(&mut std::io::stdout())
                .map_err(|e| e.to_string())?,
            "render" => {
                let mut s = Session::load(model, &text, &r)?;
                s.run_until(s.file.run.t_end.unwrap_or(run::DEFAULT_T_END))
                    .map_err(|e| e.to_string())?;
                let o = render::RenderOptions {
                    scale: 2.0,
                    ..Default::default()
                };
                let (image, warnings) = render::render(&s, view_registry(), &o)?;
                warnings.iter().for_each(|w| eprintln!("{w}"));
                let out = rest.first().map_or("out.png", String::as_str);
                std::fs::write(out, render::png(&image)?).map_err(|e| e.to_string())?;
            }
            other => return Err(format!("unknown command '{other}'")),
        }
        Ok(())
    })
}
