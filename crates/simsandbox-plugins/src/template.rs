//! A new plugin (ADR 0123, step 4 of its order): a package that works as
//! it is, its code in C, Rust or Python, for its author to change.

use std::path::Path;

/// A language a template is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    C,
    Rust,
    /// As a program (ADR 0126).
    Python,
}

impl Language {
    /// `c`, `rust` or `python`.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "c" => Some(Self::C),
            "rust" => Some(Self::Rust),
            "python" => Some(Self::Python),
            _ => None,
        }
    }

    /// The command that builds the template, or allows its program, run in
    /// its folder.
    pub fn build(self) -> &'static str {
        match self {
            Self::Python => "simsandbox plugin allow . --while-changing",
            Self::C => {
                "clang --target=wasm32-wasi -O2 -s -mexec-model=reactor -Wl,--stack-first \
                 cooling.c -o cooling.wasm"
            }
            Self::Rust => {
                "rustc --edition 2021 -O -C strip=symbols --crate-type cdylib \
                 --target wasm32-unknown-unknown cooling.rs -o cooling.wasm"
            }
        }
    }

    /// The same for a system without a clang for WebAssembly, after
    /// `python -m pip install ziglang`.
    pub fn build_with_zig(self) -> Option<String> {
        (self == Self::C).then(|| {
            self.build()
                .replace("clang ", "python -m ziglang cc ")
                .replace("-Wl,--stack-first ", "")
        })
    }

    /// Its files, by their paths in the package.
    fn files(self) -> Vec<(&'static str, &'static [u8])> {
        let [readme, code, wasm, sdk] = match self {
            Self::Python => {
                return vec![
                    (
                        "plugin.json",
                        include_bytes!("../template/python/plugin.json"),
                    ),
                    ("README.md", include_bytes!("../template/python/README.md")),
                    (
                        "cooling.py",
                        include_bytes!("../template/python/cooling.py"),
                    ),
                    ("simsandbox_plugin.py", crate::PYTHON_MODULE.as_bytes()),
                    (
                        "tests/cooling.ssbx.json",
                        include_bytes!("../template/python/tests/cooling.ssbx.json"),
                    ),
                    ("simsandbox.project.json", b"{\"format\": 1}\n"),
                ]
            }
            Self::C => [
                ("README.md", &include_bytes!("../template/c/README.md")[..]),
                ("cooling.c", include_bytes!("../template/c/cooling.c")),
                ("cooling.wasm", include_bytes!("../template/c/cooling.wasm")),
                ("simsandbox_plugin.h", crate::C_HEADER.as_bytes()),
            ],
            Self::Rust => [
                (
                    "README.md",
                    &include_bytes!("../template/rust/README.md")[..],
                ),
                ("cooling.rs", include_bytes!("../template/rust/cooling.rs")),
                (
                    "cooling.wasm",
                    include_bytes!("../template/rust/cooling.wasm"),
                ),
                ("simsandbox_plugin.rs", crate::RUST_MODULE.as_bytes()),
            ],
        };
        vec![
            ("plugin.json", include_bytes!("../template/plugin.json")),
            readme,
            code,
            wasm,
            sdk,
            (
                "tests/cooling.ssbx.json",
                include_bytes!("../template/tests/cooling.ssbx.json"),
            ),
            // So that the app reads the package around the test's model.
            ("simsandbox.project.json", b"{\"format\": 1}\n"),
        ]
    }
}

/// Write a new plugin into `folder`, which is made, or is there and empty;
/// it is named after the folder. The files written, by their paths in it.
pub fn create(folder: &Path, language: Language) -> Result<Vec<&'static str>, String> {
    let shown = folder.display();
    let taken = match std::fs::read_dir(folder) {
        Ok(mut held) => held.next().is_some(),
        Err(_) => folder.exists(),
    };
    if taken {
        return Err(format!(
            "{shown} is there and not an empty folder: a new plugin needs one of its own"
        ));
    }
    let name = std::path::absolute(folder)
        .ok()
        .and_then(|f| Some(f.file_name()?.to_string_lossy().into_owned()))
        .ok_or_else(|| format!("{shown} has no name to give the plugin"))?;
    let quoted = serde_json::Value::from(name.as_str()).to_string();
    let mut written = Vec::new();
    for (file, bytes) in language.files() {
        let at = folder.join(file);
        let bytes = match file {
            "plugin.json" => String::from_utf8_lossy(bytes)
                .replace("\"NAME\"", &quoted)
                .into_bytes(),
            "README.md" => String::from_utf8_lossy(bytes)
                .replace("BUILD", language.build())
                .replace("NAME", &name)
                .replace("FOLDER", &name)
                .into_bytes(),
            _ => bytes.to_vec(),
        };
        at.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&at, bytes))
            .map_err(|e| format!("{}: {e}", at.display()))?;
        written.push(file);
    }
    Ok(written)
}
