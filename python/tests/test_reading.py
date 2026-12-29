"""What a model may read (ADR 0092): its project folder and the folders
``allow_read`` or ``SIMSANDBOX_READ`` name."""

from __future__ import annotations

import os
from pathlib import Path

import pytest

import simsandbox as ss

MODEL = {
    "format": 1,
    "run": {"t_end": 1.0, "dt": 0.5},
    "blocks": [{"name": "wind", "type": "input.file", "settings": {"file": "../data/wind.csv"}}],
    "connections": [],
}


@pytest.fixture
def model(tmp_path: Path) -> Path:
    (tmp_path / "models").mkdir()
    (tmp_path / "data").mkdir()
    (tmp_path / "data" / "wind.csv").write_text("t,v\n0,1\n1,3\n")
    path = tmp_path / "models" / "m.ssbx.json"
    ss.Model(MODEL).save(path)
    return path


def test_a_path_outside_is_refused_and_listed(model: Path) -> None:
    report = ss.check(model)
    assert not report["ok"]
    [error] = report["errors"]
    assert error["path"] == "blocks[0].settings.file"
    data = os.path.realpath(model.parent.parent / "data")
    assert f"--allow-read {data}" in error["message"]
    assert report["reads"] == [{"path": os.path.join(data, "wind.csv"), "in": "refused"}]
    with pytest.raises(ss.ModelError, match="may not be read"):
        ss.Model.load(model).run()


def test_allow_read_grants_a_folder(model: Path) -> None:
    data = model.parent.parent / "data"
    report = ss.check(model, allow_read=[data])
    assert report["ok"], report
    assert [r["in"] for r in report["reads"]] == ["granted"]
    m = ss.Model.load(model, allow_read=[data])
    assert m.copy().run()["wind.v"][-1] == 3.0
    # The grant is the model's in Python, never written in its file.
    assert "allow" not in m.to_json()
    # And ends with the call.
    assert not ss.check(model)["ok"]
    with pytest.raises(TypeError):
        ss.Model.load(model, allow_read=str(data))


def test_the_environment_grants(model: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    data = model.parent.parent / "data"
    monkeypatch.setenv("SIMSANDBOX_READ", os.pathsep.join(["/nowhere", str(data)]))
    assert ss.check(model)["ok"]


def test_a_project_marker_shares_data(model: Path) -> None:
    marker = model.parent.parent / "simsandbox.project.json"
    marker.write_text('{"format": 1}')
    report = ss.check(model)
    assert report["ok"], report
    assert [r["in"] for r in report["reads"]] == ["project"]
    marker.write_text('{"format": 2}')
    [error] = ss.check(model)["errors"]
    assert "format 2" in error["message"]


def test_a_model_not_saved_reads_only_what_is_allowed(model: Path) -> None:
    data = model.parent.parent / "data"
    m = ss.Model()
    m.add_block("wind", "input.file", settings={"file": str(data / "wind.csv")})
    assert not ss.check(m)["ok"]
    m.allow_read = [str(data)]
    assert ss.check(m)["ok"]


def test_a_sweep_on_several_threads_reads_what_is_allowed(model: Path) -> None:
    data = model.parent.parent / "data"
    m = ss.Model.load(model, allow_read=[data])
    m.add_block("double", "eq.equations", equations=["input v", "param k = 2", "y = k * v"])
    m.connect("wind.v", "double.v")
    m.as_study(("double.k", 1.0, 3.0, 5), design="grid")
    report = ss.check(m)
    assert report["ok"], report["errors"]
    m.run()
