"""Runs with real models. `pytest -m real`; each test is skipped when its models are not installed.
KARA_TEST_DEVICE=cpu keeps them off the GPU. Audio is synthesised here, so there is nothing to download."""

import json
import os
import subprocess
import sys
import threading
import time
from pathlib import Path

import numpy as np
import pytest
import soundfile as sf

from conftest import have
from kara_worker.context import Ctx

pytestmark = pytest.mark.real
DEVICE = os.environ.get("KARA_TEST_DEVICE", "auto")
SR = 44100
TUNE = [
    (60, 0.5),
    (62, 0.5),
    (64, 0.5),
    (65, 0.5),
    (67, 1.0),
    (0, 0.4),
    (69, 0.5),
    (67, 0.5),
    (64, 1.2),
    (0, 0.4),
    (62, 0.4),
    (60, 1.2),
]


def voice(tune, sr=SR, seed=0):
    """A crude singing voice: harmonics shaped by vowel formants, vibrato, short fades."""
    rng, out = np.random.default_rng(seed), [np.zeros(int(0.5 * sr))]
    for k, (m, s) in enumerate(tune):
        n = int(s * sr)
        if not m:
            out.append(np.zeros(n))
            continue
        t = np.arange(n) / sr
        f = 440 * 2 ** ((m - 69 + 0.25 * np.sin(2 * np.pi * 5.5 * t) * np.clip(t / 0.4, 0, 1)) / 12)
        ph = 2 * np.pi * np.cumsum(f) / sr
        formants = [[(700, 130), (1220, 120), (2600, 200)], [(500, 100), (1750, 120), (2450, 180)]][
            k % 2
        ]
        x = sum(
            sum(np.exp(-(((h * f.mean() - c) / (2 * b)) ** 2)) for c, b in formants)
            * np.sin(h * ph)
            + 0.02 * np.sin(h * ph)
            for h in range(1, 20)
        )
        env = np.minimum(1, np.minimum(t / 0.03, (s - t) / 0.05)).clip(0)
        out.append((x + 0.01 * rng.normal(size=n)) * env)
    x = np.concatenate([*out, np.zeros(int(0.5 * sr))])
    return (0.3 * x / np.abs(x).max()).astype(np.float32)


def run(method, **p):
    from kara_worker.methods import METHODS

    return METHODS[method]({"device": DEVICE, **p}, Ctx())


def truth():
    t, out = 0.5, []
    for m, s in TUNE:
        if m:
            out.append((t, t + s, m))
        t += s
    return out


@pytest.mark.parametrize("notes", ["game-1.0.3-large", "none"])
def test_melody_finds_the_notes(tmp_path, notes):
    if not have("rmvpe", *([notes] if notes != "none" else [])):
        pytest.skip("models are not installed")
    x = voice(TUNE)
    sf.write(tmp_path / "v.wav", x, SR)
    r = run("melody", input=str(tmp_path / "v.wav"), note_model=notes, beat_model="none")
    cents = np.array(r["f0"]["cents"])
    assert abs(len(cents) - len(x) / SR * 100) <= 1 and len(r["f0"]["rms_db"]) == len(cents)
    for a, b, m in truth():
        mid = cents[int(a * 100) + 10 : int(b * 100) - 10]
        assert (np.abs(mid - m * 100) < 60).mean() > 0.9, f"pitch of note {m}"
    got = r["notes"]
    hits = [
        any(abs(n["start_ms"] / 1000 - a) < 0.08 and abs(n["midi"] - m) < 0.5 for n in got)
        for a, b, m in truth()
    ]
    print(notes, sum(hits), "of", len(hits), "notes;", len(got), "found")
    assert sum(hits) >= 0.8 * len(hits) and len(got) <= len(hits) + 3


def test_beats_of_a_click_track(tmp_path):
    if not have("rmvpe", "beat-this"):
        pytest.skip("models are not installed")
    rng, x = np.random.default_rng(0), np.zeros(SR * 20, np.float32)
    for k in range(40):  # 120 bpm: kick on every beat, noise on 2 and 4
        i, n = int(k * 0.5 * SR), int(0.12 * SR)
        t = np.arange(n) / SR
        x[i : i + n] += (
            0.6 * np.sin(2 * np.pi * 60 * t) * np.exp(-t * 30)
            + (0.3 * rng.normal(size=n) * np.exp(-t * 40) if k % 2 else 0)
        ).astype(np.float32)
    sf.write(tmp_path / "m.wav", x, SR)
    r = run("melody", input=str(tmp_path / "m.wav"), note_model="none")
    assert abs(r["bpm"] - 120) < 1.5
    b = np.array(r["beats_ms"])
    assert np.median(np.abs((b + 250) % 500 - 250)) < 40


def test_separation_is_exact_in_length_and_sums_up(tmp_path):
    if not have("bs-roformer-leap-xe"):
        pytest.skip("model is not installed")
    x = np.stack([voice(TUNE[:4]), voice(TUNE[:4], seed=1) * 0.8])[:, : SR * 2 + 7]
    sf.write(tmp_path / "in.wav", x.T, SR, subtype="FLOAT")
    r = run(
        "separate",
        input=str(tmp_path / "in.wav"),
        out_dir=str(tmp_path / "o"),
        model="bs-roformer-leap-xe",
        stems=["instrumental", "vocals"],
    )
    v, sr = sf.read(r["files"]["vocals"])
    i, _ = sf.read(r["files"]["instrumental"])
    assert sr == 48000 and len(v) == len(i) == -(-x.shape[1] * 48000 // SR) == r["samples"]
    from kara_worker.dsp import resample

    assert np.abs(v + i - resample(x, SR, 48000).T).max() < 1e-5


def test_worker_process_and_cancel(tmp_path):
    if not have("w2v-bert-lyrics"):
        pytest.skip("model is not installed")
    sf.write(tmp_path / "v.wav", np.tile(voice(TUNE), 12), SR)
    env = {**os.environ, "PYTHONPATH": str(Path(__file__).resolve().parents[1])}
    p = subprocess.Popen(
        [sys.executable, "-X", "utf8", "-u", "-m", "kara_worker"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        env=env,
    )
    watchdog = threading.Timer(240, p.kill)
    watchdog.start()

    def send(**m):
        p.stdin.write(json.dumps(m).encode() + b"\n")
        p.stdin.flush()

    def reply(rid):
        while True:
            m = json.loads(p.stdout.readline())
            if m.get("id") == rid and "event" not in m:
                return m

    try:
        assert json.loads(p.stdout.readline())["event"] == "ready"
        send(id=1, method="probe")
        r = reply(1)["result"]
        assert {"torch", "cuda", "device", "vram_total_mb", "vram_free_mb"} <= r.keys()
        send(
            id=2,
            method="align",
            params={
                "input": str(tmp_path / "v.wav"),
                "lang": "en",
                "model": "w2v-bert-lyrics",
                "device": DEVICE,
                "lines": [{"id": "a", "text": "la la", "tokens": ["la", "la"]}],
            },
        )
        while json.loads(p.stdout.readline()).get("value", 0) < 0.12:
            pass
        t = time.monotonic()
        send(id=3, method="cancel", params={"target": 2})
        assert reply(2)["error"]["code"] == "cancelled"
        assert time.monotonic() - t < 1.5
        send(id=4, method="transcribe", params={"input": str(tmp_path / "gone.wav")})
        assert reply(4)["error"]["code"] == "not_found"
        send(id=5, method="unload")
        assert reply(5)["result"] == {}
        p.stdin.close()
        assert p.wait(20) == 0
    finally:
        watchdog.cancel()
        p.kill()


@pytest.mark.skipif(DEVICE == "cpu", reason="needs the GPU")
@pytest.mark.parametrize("limit_mb", [200, 20])  # runs out while running, runs out while loading
def test_notes_move_to_the_cpu_when_gpu_memory_runs_out(tmp_path, monkeypatch, limit_mb):
    from kara_worker.errors import GpuOutOfMemory
    from kara_worker.methods import METHODS, runtime
    from kara_worker.tasks.melody import Game

    if not have("rmvpe", "game-1.0.3-large"):
        pytest.skip("models are not installed")
    monkeypatch.setattr(Game, "LIMIT_MB", limit_mb)
    sf.write(tmp_path / "v.wav", voice(TUNE), SR)
    p = {"input": str(tmp_path / "v.wav"), "note_model": "game-1.0.3-large", "beat_model": "none"}
    runtime().unload()
    assert METHODS["melody"]({**p, "device": "auto"}, Ctx())["notes"]
    assert runtime()._models["game-1.0.3-large"].device == "cpu"
    runtime().unload()
    with pytest.raises(GpuOutOfMemory):
        METHODS["melody"]({**p, "device": "cuda"}, Ctx())
    runtime().unload()
