"""Type stubs for ``simsandbox._native``, the extension module built from
``python/src/lib.rs`` (PyO3). Keep them in step with it: every function,
argument name, default and return type. ``tests/test_stubs.py`` checks the
names and signatures against the built module.

Model files go in and reports come out as JSON text; numbers come back as
little-endian ``f64`` bytes. The ``_``-prefixed ``TypedDict`` classes exist
only here, to type the dicts the runs return.
"""

import os
from collections.abc import Sequence
from pathlib import Path
from typing import TypedDict

__all__ = [
    "ModelError",
    "describe",
    "test_plugin",
    "new_plugin",
    "allow_plugin",
    "allowed_plugins",
    "disallow_plugin",
    "end_programs",
    "add_plugin",
    "plugin_types",
    "promote",
    "enter_folder",
    "leave_folder",
    "native_code",
    "run_composition",
    "schema",
    "check",
    "examples",
    "run",
    "run_probes",
    "model_hash",
    "made_with",
    "run_schema",
    "version_note",
    "utc_now",
    "run_file",
    "render",
    "render_diagram",
    "start_from",
    "group",
    "duplicate",
    "arrange",
    "sources",
    "definition",
    "study",
    "mass_from_shape",
    "repeat_body",
    "study_model",
    "strategy",
    "upgrade",
    "connection_problem",
    "block_problem",
    "explain",
    "scene_problem",
    "expose",
    "offer_output",
    "apply_views",
    "__version__",
]

__version__: str

class ModelError(ValueError):
    """A model file that cannot be loaded, run or rendered."""

# (t, key, value): a change made during a run (ADR 0058).
_Event = tuple[float, str, float]

class _RunResults(TypedDict):
    rows: int
    # (name, [rows], bytes)
    index: list[tuple[str, list[int], bytes]]
    # (name, shape as JSON, bytes)
    outputs: list[tuple[str, str, bytes]]
    # (name, dim, [bytes per row])
    populations: list[tuple[str, int, list[bytes]]]
    # (name, dim, [bytes per row]); each frame [version, n, ids…, values…]
    over_rows: list[tuple[str, int, list[bytes]]]
    # JSON text: null or the speed and accuracy labels.
    labels: str
    notes: list[str]
    warnings: list[str]

class _CompositionResults(TypedDict):
    models: list[tuple[str, _RunResults]]
    tick: float
    warnings: list[str]

# (name, times bytes, [(signal, bytes)], [(field, dims, bytes)],
#  [(population, dim, [bytes per sample])], [(over rows, dim, [bytes per sample])])
_ProbeRecord = tuple[
    str,
    bytes,
    list[tuple[str, bytes]],
    list[tuple[str, list[int], bytes]],
    list[tuple[str, int, list[bytes]]],
    list[tuple[str, int, list[bytes]]],
]

class _ProbeResults(TypedDict):
    probes: list[_ProbeRecord]
    files: list[Path]
    # JSON text: {"budget", "held", "parts"}.
    memory: str
    # JSON text: null or the speed and accuracy labels.
    labels: str
    warnings: list[str]

def describe(name: str | None = None) -> str: ...
def schema() -> str: ...
def test_plugin(folder: str) -> str: ...
def new_plugin(folder: str, language: str) -> str: ...
def allow_plugin(folder: str, program: str | None, while_changing: bool) -> str: ...
def allowed_plugins() -> str: ...
def disallow_plugin(what: str) -> str: ...
def end_programs() -> None: ...
def add_plugin(text: str, folder: str) -> tuple[str, str]: ...
def plugin_types(text: str) -> list[str]: ...
def check(text: str, agent: bool = False) -> str: ...
def native_code(on: bool) -> list[str]: ...
def model_hash(text: str) -> str: ...
def made_with() -> str: ...
def version_note(made_with: str) -> str | None: ...
def utc_now() -> str: ...
def run_file(text: str) -> str: ...
def run_schema() -> str: ...
def examples() -> list[tuple[str, str, str | None]]: ...
def run(
    text: str,
    t_end: float | None = None,
    dt: float | None = None,
    track: Sequence[_Event] | None = None,
    signals: Sequence[str] | None = None,
    every: int = 1,
    start: str | None = None,
    ended: str | None = None,
) -> _RunResults: ...
def run_composition(
    text: str,
    t_end: float | None = None,
    signals: Sequence[str] | None = None,
    every: int = 1,
) -> _CompositionResults: ...
def run_probes(
    text: str,
    t_end: float | None = None,
    dt: float | None = None,
    track: Sequence[_Event] | None = None,
    names: Sequence[str] | None = None,
    save: str | os.PathLike[str] | None = None,
    memory: float | None = None,
    start: str | None = None,
) -> _ProbeResults: ...
def render(
    text: str,
    t_end: float | None = None,
    view: int | None = None,
    width: float = 1200.0,
    height: float = 800.0,
    scale: float = 1.0,
    light: bool = False,
    track: Sequence[_Event] | None = None,
    start: str | None = None,
) -> tuple[bytes, list[str]]: ...
def render_diagram(
    text: str,
    width: float = 1200.0,
    height: float = 800.0,
    scale: float = 1.0,
    light: bool = False,
    inside: str | None = None,
    data: bool = True,
    values: bool = False,
    expand: Sequence[str] = ...,
    components: bool = False,
    wired: bool = False,
) -> bytes: ...
def start_from(text: str, t: float) -> tuple[str, list[str]]: ...
def group(text: str, blocks: Sequence[str]) -> tuple[str, str]: ...
def duplicate(text: str, blocks: Sequence[str]) -> tuple[str, str]: ...
def arrange(text: str) -> tuple[str, int]: ...
def sources(text: str, target: str, from_block: str | None = None) -> str: ...
def definition(text: str, block: str) -> str: ...
def study(text: str, block: str) -> tuple[str, str]: ...
def mass_from_shape(text: str, block: str, body: str, density: float | None = None) -> tuple[str, str]: ...
def repeat_body(text: str, block: str, body: str, n: int) -> tuple[str, str]: ...
def strategy(text: str, spec: str, target: str | None = None) -> tuple[str, str]: ...
def study_model(text: str) -> tuple[str, str]: ...
def promote(text: str, filter: str, to: str | None = None) -> tuple[str, str]: ...
def enter_folder(
    folder: str | None, allow_read: list[str], allow_program: list[str], computing: bool
) -> None: ...
def leave_folder() -> None: ...
def upgrade(text: str) -> tuple[str, list[str], list[str]]: ...
def connection_problem(text: str, source: str, target: str) -> str | None: ...
def block_problem(block: str) -> str | None: ...
def explain(text: str, json: bool = False, part: str = "", depth: int = 1) -> str: ...
def scene_problem(text: str, scene: str) -> str | None: ...
def expose(text: str, model: str | None, key: str, name: str | None = None) -> tuple[str, str]: ...
def offer_output(text: str, model: str | None, signal: str, name: str | None = None) -> tuple[str, str]: ...
def apply_views(text: str, views: str, replace: bool = False) -> str: ...
