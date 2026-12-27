"""Models that only improve a result must not cost the result when they fail."""

import sys
import threading

import numpy as np
import pytest

from kara_worker import audio
from kara_worker.context import Ctx
from kara_worker.errors import EnvironmentBroken, GpuOutOfMemory, ModelFailed, describe
from kara_worker.tasks import melody as mel
from kara_worker.tasks import separate as sep
from kara_worker.tasks import transcribe as tr


class Rt:
    """Loads fakes; `fail` maps a model id to the errors it raises one after another."""

    def __init__(self, nets, fail):
        self.nets, self.fail, self.unloads = nets, fail, 0

    def device(self, model_id, params, ctx):
        if errors := self.fail.get(model_id):
            raise errors.pop(0)
        return "cpu"

    def get(self, model_id, device, load, ctx):
        return self.nets[model_id]

    def unload(self):
        self.unloads += 1


def ctx():
    return Ctx(lambda m: None, threading.Event())


@pytest.fixture
def song(tmp_path):
    t = np.arange(audio.OUT_SR * 2) / audio.OUT_SR
    x = np.stack([np.sin(2 * np.pi * 220 * t)] * 2).astype(np.float32) * 0.3
    path = tmp_path / "in.flac"
    audio.write_flac(path, x)
    return path


@pytest.mark.parametrize(
    "errors,has_lead",
    [
        ([], True),
        ([GpuOutOfMemory("x")], True),
        ([GpuOutOfMemory("x"), GpuOutOfMemory("x")], False),
        ([ModelFailed("x")], False),
    ],
)
def test_split_is_optional(song, tmp_path, monkeypatch, errors, has_lead):
    monkeypatch.setattr(sep, "resolve", lambda task, want, tier: want)
    monkeypatch.setattr(sep, "_second_choice", lambda *a: None)
    ids = list(sep.ARCH)[:2]
    rt = Rt({ids[0]: lambda x, c: x * 0.5, ids[1]: lambda x, c: x * 0.9}, {ids[1]: list(errors)})
    r = sep.separate(
        rt,
        {
            "input": str(song),
            "out_dir": str(tmp_path / "out"),
            "model": ids[0],
            "karaoke_model": ids[1],
        },
        ctx(),
    )
    assert r["files"]["instrumental"] and r["files"]["vocals"]
    assert bool(r["files"]["lead"]) == has_lead and bool(r["files"]["backing"]) == has_lead
    assert (r["karaoke_model"] == ids[1]) == has_lead


def test_a_broken_environment_is_not_hidden(song, tmp_path, monkeypatch):
    monkeypatch.setattr(sep, "resolve", lambda task, want, tier: want)
    monkeypatch.setattr(sep, "_second_choice", lambda *a: None)
    ids = list(sep.ARCH)[:2]
    rt = Rt({ids[0]: lambda x, c: x * 0.5}, {ids[1]: [EnvironmentBroken("no torch")]})
    with pytest.raises(EnvironmentBroken):
        sep.separate(
            rt,
            {
                "input": str(song),
                "out_dir": str(tmp_path / "out"),
                "model": ids[0],
                "karaoke_model": ids[1],
            },
            ctx(),
        )
    assert describe(EnvironmentBroken("x"))["code"] == "environment_broken"
    assert describe(ModuleNotFoundError("No module named 'torch'"))["code"] == "environment_broken"
    assert describe(FileNotFoundError(2, "gone"))["code"] == "internal"


@pytest.mark.parametrize("error", [GpuOutOfMemory("x"), ModelFailed("x")])
def test_beats_are_optional(song, monkeypatch, error):
    monkeypatch.setattr(mel, "resolve", lambda task, want, tier: want)
    monkeypatch.setattr(
        mel,
        "activity",
        lambda rt, x: type(
            "A", (), {"on": np.ones(200, bool), "db": np.full(200, -20.0), "talk": lambda s: []}
        )(),
    )
    monkeypatch.setattr(mel, "phrases", lambda *a, **k: [])
    rt = Rt({"rmvpe": lambda x, c: np.full(200, 60.0)}, {"beats": [error]})
    r = mel.melody(
        rt,
        {"input": str(song), "f0_model": "rmvpe", "note_model": "none", "beat_model": "beats"},
        ctx(),
    )
    assert len(r["f0"]["cents"]) == 200 and r["beats_ms"] == [] and r["bpm"] is None


@pytest.mark.parametrize("error", [GpuOutOfMemory("x"), ModelFailed("x")])
def test_word_times_are_estimated_without_an_aligner(monkeypatch, error):
    act = type("A", (), {"on": np.ones(400, bool), "db": np.full(400, -20.0)})()
    h = type(
        "H", (), {"text": "la la la", "spans": [], "lang": "en", "confidence": 0.9, "cut": False}
    )()

    def fail(*a):
        raise error

    monkeypatch.setattr(tr, "_by_aligner", fail)
    lines = tr._timed(Rt({}, {}), {}, None, act, [(0, 3000, h)], "en", ctx())
    assert [t["text"] for t in lines[0]["tokens"]] == ["la", "la", "la"]


@pytest.mark.parametrize("model,hint", [(sep.DEMUCS, 0.5), ("mel-roformer-kim", 0.0)])
def test_rough_vocals_are_split_with_some_instruments(song, tmp_path, monkeypatch, model, hint):
    monkeypatch.setattr(sep, "resolve", lambda task, want, tier: want)
    monkeypatch.setattr(sep, "_second_choice", lambda *a: None)
    seen, split = [], "bs-roformer-karaoke-anvuew"
    rt = Rt(
        {
            model: lambda x, c: x * 0.5,
            split: lambda x, c: (seen.append(float(np.abs(x).max())), x)[1],
        },
        {},
    )
    r = sep.separate(
        rt,
        {
            "input": str(song),
            "out_dir": str(tmp_path / "out"),
            "model": model,
            "karaoke_model": split,
        },
        ctx(),
    )
    assert seen[0] == pytest.approx(0.3 * (0.5 + hint * 0.5), rel=0.05)
    lead, _ = audio.read(r["files"]["lead"])
    assert np.abs(lead[:, 9600:-9600]).max() == pytest.approx(
        0.15, rel=0.05
    )  # never louder than the vocals


def test_fast_separator_can_be_reused(monkeypatch, tmp_path):
    """The runtime asks a loaded model for its device; the second song failed without it."""
    session = type(
        "Session",
        (),
        {"__init__": lambda s, *a, **k: None, "get_providers": lambda s: ["CPUExecutionProvider"]},
    )
    monkeypatch.setitem(
        sys.modules,
        "onnxruntime",
        type("ort", (), {"SessionOptions": type("O", (), {}), "InferenceSession": session}),
    )
    monkeypatch.setattr(sep, "require", lambda i: tmp_path)
    m = sep._separator(sep.DEMUCS, "cpu")
    assert (m.id, m.device) == (sep.DEMUCS, "cpu")
