"""The choice of the Apple GPU and the way back to the processor, without a Mac."""

import os
import sys
import threading
import types

import numpy as np
import pytest

from kara_worker import audio, manifest
from kara_worker import runtime as R
from kara_worker.context import Ctx
from kara_worker.errors import Cancelled, GpuOutOfMemory, InvalidInput, ModelFailed, is_oom
from kara_worker.tasks import align
from kara_worker.tasks import asr
from kara_worker.tasks import separate as sep
from kara_worker.tasks import transcribe as tr

MB = 1 << 20
MODELS = {
    "big": {"vram_mb": 6100, "vram_min_mb": 4300, "family": "a"},
    "small": {"vram_mb": 1500, "family": "b"},
    "twin": {"vram_mb": 2000, "family": "b"},
    "notes": {"vram_mb": 900, "family": "b", "files": [{"path": "m.onnx"}]},
    "zipped": {"vram_mb": 900, "family": "b", "files": [{"path": "m.zip", "provides": ["e.onnx"]}]},
}


@pytest.fixture
def mac(monkeypatch):
    """A Mac with 16 GB. `held` is what our own tensors take."""
    c = types.SimpleNamespace(ram=16384, metal=11800, held=0, limit=None, cleared=0, right=True)
    mps = types.SimpleNamespace(
        recommended_max_memory=lambda: c.metal * MB,
        current_allocated_memory=lambda: c.held * MB,
        set_per_process_memory_fraction=lambda f: setattr(c, "limit", f),
        empty_cache=lambda: setattr(c, "cleared", c.cleared + 1),
    )
    c.torch = types.SimpleNamespace(
        cuda=types.SimpleNamespace(is_available=lambda: False),
        backends=types.SimpleNamespace(mps=types.SimpleNamespace(is_available=lambda: True)),
        mps=mps,
    )
    pages = {"SC_PHYS_PAGES": lambda: c.ram * MB // 16384, "SC_PAGE_SIZE": lambda: 16384}
    monkeypatch.setattr(os, "sysconf", lambda k: pages[k](), raising=False)
    monkeypatch.setattr(R, "torch", lambda: c.torch)
    monkeypatch.setattr(R, "_mps_right", None)
    monkeypatch.setattr(R, "mps_counts_right", lambda: c.right)
    monkeypatch.setattr(R, "entry", lambda m: MODELS[m])
    monkeypatch.delenv("KARAOKE_MPS", raising=False)
    return c


def net(device):
    return types.SimpleNamespace(device=device)


def test_the_apple_gpu_is_found_and_can_be_turned_off(mac, monkeypatch):
    assert R.Runtime().device("small", {}, Ctx()) == "mps"
    assert R.Runtime().device("small", {"device": "mps"}, Ctx()) == "mps"
    assert R.Runtime().device("small", {"device": "cpu"}, Ctx()) == "cpu"
    with pytest.raises(GpuOutOfMemory):
        R.Runtime().device("small", {"device": "cuda"}, Ctx())
    with pytest.raises(InvalidInput):
        R.Runtime().device("small", {"device": "metal"}, Ctx())
    monkeypatch.setenv("KARAOKE_MPS", "0")
    assert R.Runtime().device("small", {}, Ctx()) == "cpu"
    monkeypatch.setenv("KARAOKE_MPS", "1")
    mac.torch.backends.mps.is_available = lambda: False
    assert R.Runtime().device("small", {}, Ctx()) == "cpu"


def test_a_gpu_that_counts_wrong_is_not_used(mac):
    mac.right = False
    assert R.Runtime().device("small", {}, Ctx()) == "cpu"


def test_models_for_onnx_runtime_stay_on_the_cpu(mac):
    assert [R.Runtime().device(m, {}, Ctx()) for m in ("notes", "zipped")] == ["cpu", "cpu"]
    from kara_worker.manifest import manifest

    files = {m["id"]: m for m in manifest()["models"]}
    for m in ("htdemucs-ft-vocals", "game-1.0.3-large", "rmvpe", "bs-roformer-leap-xe"):
        MODELS[m] = files[m]
    got = [R.Runtime().device(m, {}, Ctx()) for m in list(MODELS)[-4:]]
    assert got == ["cpu", "cpu", "mps", "mps"]


@pytest.mark.parametrize(
    "ram,metal,share",
    [(8192, 5461, 3072), (16384, 11800, 10922), (24576, 17000, 16384), (65536, 43000, 43000)],
)
def test_memory_is_a_share_of_the_ram(mac, ram, metal, share):
    mac.ram, mac.metal, mac.held = ram, metal, 1000
    free, total = R.Runtime().vram()
    assert abs(total - share) <= 1 and free == total - 1000
    assert R.Runtime().device("small", {}, Ctx()) == "mps"
    # A float up to 1: PyTorch refuses integers, and 0 would mean no limit.
    assert isinstance(mac.limit, float) and mac.limit == pytest.approx(share / metal, abs=1e-3)


def test_a_model_that_never_fits_goes_to_the_cpu_without_waiting(mac):
    mac.ram, mac.metal = 8192, 5461
    assert R.Runtime().device("big", {"wait_vram_s": 60}, Ctx()) == "cpu"


def test_own_models_make_room(mac):
    rt, mac.held = R.Runtime(), 10000
    rt._models, rt._family = {"twin": net("mps")}, "b"
    R._mps_right = True
    assert rt.device("small", {}, Ctx()) == "mps" and not rt._models and mac.cleared == 1
    rt._models, rt._family = {"twin": net("mps")}, "b"
    assert rt.device("big", {}, Ctx()) == "mps" and not rt._models


class Work:
    """Remembers where it ran; `mps` is what happens on the GPU."""

    def __init__(self, mps, cpu="good"):
        self.at, self.mps, self.cpu = [], mps, cpu

    def __call__(self, n):
        self.at.append(n.device)
        r = self.mps if n.device == "mps" else self.cpu
        if isinstance(r, BaseException):
            raise r
        return r


def go(rt, work, check=None, model="small"):
    return R.on_device(rt, model, {}, Ctx(), net, work, check)


def test_a_good_result_is_kept(mac):
    w = Work("good")
    assert go(R.Runtime(), w, lambda y: None) == ("good", "mps") and w.at == ["mps"]


@pytest.mark.parametrize(
    "error",
    [
        RuntimeError("Placeholder shape mismatches"),
        NotImplementedError("The operator 'aten::x' is not implemented for the MPS device"),
        ModelFailed("invalid numbers"),
        TypeError("Cannot convert a MPS Tensor to float64 dtype"),
    ],
)
def test_a_failure_is_repeated_once_on_the_cpu(mac, caplog, error):
    rt, w = R.Runtime(), Work(error)
    assert go(rt, w) == ("good", "cpu") and w.at == ["mps", "cpu"]
    assert "small on the Apple GPU" in caplog.text
    rt.unload()
    assert go(rt, w) == ("good", "cpu") and w.at[2:] == ["cpu"], "it is not tried again"


@pytest.mark.parametrize(
    "error",
    [
        RuntimeError("MPS backend out of memory (MPS allocated: 9.00 GB, max allowed: 9.10 GB)"),
        RuntimeError("Invalid buffer size: 14.40 GiB"),
        GpuOutOfMemory("small: out of memory at the smallest setting"),
    ],
)
def test_out_of_memory_does_not_count_against_the_model(mac, error):
    rt, w = R.Runtime(), Work(error)
    assert is_oom(error) or isinstance(error, GpuOutOfMemory)
    assert go(rt, w) == ("good", "cpu")
    assert go(rt, w) == ("good", "cpu") and w.at == ["mps", "cpu", "cpu"], "stays for this step"
    rt.unload()
    go(rt, w)
    assert w.at[3:] == ["mps", "cpu"]


def test_a_doubtful_result_is_compared_with_the_cpu(mac):
    empty = lambda y: "nothing" if y == "" else None
    rt, w = R.Runtime(), Work("", "words")
    assert go(rt, w, empty) == ("words", "cpu")
    rt.unload()
    assert go(rt, w, empty) == ("words", "cpu") and w.at == ["mps", "cpu", "cpu"]
    rt, w = R.Runtime(), Work("", "")
    assert go(rt, w, empty) == ("", "cpu")
    rt.unload()
    go(rt, w, empty)
    assert w.at == ["mps", "cpu", "mps", "cpu"], "the GPU was right"


def test_a_failure_on_the_cpu_as_well_is_reported(mac):
    with pytest.raises(ModelFailed, match="cpu"):
        go(R.Runtime(), Work(ModelFailed("gpu"), ModelFailed("cpu")))


@pytest.mark.parametrize("error", [Cancelled(), InvalidInput("x"), ImportError("torch")])
def test_what_is_not_the_fault_of_the_gpu_is_not_repeated(mac, error):
    w = Work(error)
    with pytest.raises(type(error)):
        go(R.Runtime(), w)
    assert w.at == ["mps"]


def test_loading_can_fail_too(mac):
    def load(d):
        if d == "mps":
            raise RuntimeError("no")
        return net(d)

    assert R.on_device(R.Runtime(), "small", {}, Ctx(), load, Work("x"))[1] == "cpu"


@pytest.mark.parametrize("error", [RuntimeError("x"), GpuOutOfMemory("x"), ModelFailed("x")])
def test_other_devices_do_not_repeat_anything(monkeypatch, error):
    class Rt:
        def device(self, *a):
            return "cuda"

        def get(self, m, device, load, ctx):
            return load(device)

    w = Work("", error)
    with pytest.raises(type(error)):
        go(Rt(), w)
    assert w.at == ["cuda"]


def test_half_precision(mac):
    mac.torch.bfloat16, mac.torch.float32 = "bf16", "f32"
    assert (R.half("mps"), R.half("cpu")) == ("bf16", "f32")


# ---- what the tasks make of bad results ----


class Rt(R.Runtime):
    """Every model may use the GPU, and `fake` says what each one is."""

    def __init__(self, fake):
        super().__init__()
        self.fake, self.at = fake, []

    def device(self, model_id, params, ctx):
        return "cpu" if model_id in self._distrusted else "mps"

    def get(self, model_id, device, load, ctx):
        self.at.append((model_id, device))
        return self.fake(device)

    def unload(self):
        pass


@pytest.mark.parametrize("bad", [np.nan, np.inf, 0.0, 1e3])
def test_garbage_from_the_separator_is_never_used(tmp_path, monkeypatch, bad):
    """The network itself is real torch on the CPU that only claims to be on the Apple GPU."""
    import torch

    class Net:
        def __init__(self, device):
            self.device = device

        def __call__(self, wav, step):
            step(1, 1)
            return wav * 0.5 if self.device == "cpu" else torch.full_like(wav, bad)

    def separator(device):
        s = sep.Separator.__new__(sep.Separator)
        s.id, s.device, s.chunk, s.stems = "bs-roformer-leap-xe", device, 110250, 1
        s.net = Net(device)
        return s

    monkeypatch.setattr(torch.mps, "synchronize", lambda: None)
    monkeypatch.setattr(torch.Tensor, "to", lambda x, *a, **k: x)
    monkeypatch.setattr(sep, "resolve", lambda task, want, tier: want)
    monkeypatch.setattr(sep, "_second_choice", lambda *a: None)
    x = 0.3 * np.sin(np.arange(audio.OUT_SR * 3) * 0.03, dtype=np.float32)
    audio.write_flac(tmp_path / "in.flac", np.stack([x, x]))
    rt, m = Rt(separator), "bs-roformer-leap-xe"
    p = {"input": str(tmp_path / "in.flac"), "out_dir": str(tmp_path / "out"), "model": m}
    r = sep.separate(rt, p, Ctx(lambda e: None, threading.Event()))
    assert rt.at == [(m, "mps"), (m, "cpu")] and r["device"] == "cpu"
    v, _ = audio.read(r["files"]["vocals"])
    assert np.abs(v[:, 9600:-9600]).max() == pytest.approx(0.15, rel=0.05)


def test_a_transcript_without_words_is_heard_again(monkeypatch):
    class Net:
        BATCH = [4]

        def __init__(self, device):
            self.device = device

        def __call__(self, clips, lang, ctx):
            said, sure = {"mps": ("", 0.0), "cpu": ("la la la la", 0.9)}[self.device]
            return [asr.Heard(said, sure, "en") for _ in clips]

    act = types.SimpleNamespace(on=np.ones(800, bool), db=np.full(800, -20.0))
    monkeypatch.setattr(tr.audio, "load_mono", lambda f, sr: np.ones(sr * 8, np.float32))
    monkeypatch.setattr(tr, "activity", lambda rt, x: act)
    monkeypatch.setattr(tr, "phrases", lambda a: [(0, 4000), (4000, 8000)])
    monkeypatch.setattr(manifest, "missing_files", lambda m: [])
    monkeypatch.setattr(tr, "_by_aligner", lambda *a: (_ for _ in ()).throw(ModelFailed("x")))
    rt, m = Rt(Net), "qwen3-asr-1.7b"
    r = tr.transcribe(rt, {"input": "x", "lang": "en", "model": m}, Ctx())
    assert rt.at == [(m, "mps"), (m, "cpu")]
    assert [s["text"] for s in r["segments"]] == ["la la la la"] * 2


def test_numbers_that_are_none_are_heard_again(monkeypatch):
    monkeypatch.setattr(manifest, "missing_files", lambda m: [])
    sure = {"mps": float("nan"), "cpu": 0.8}
    rt = Rt(net)
    work = lambda n: [asr.Heard("la", sure[n.device])]
    assert asr.on_asr(rt, "qwen3-asr-1.7b", {}, Ctx(), work)[0].confidence == 0.8
    assert len(rt.at) == 2


@pytest.mark.parametrize("loud,runs", [(0.3, 2), (0.0, 1)])
def test_an_aligner_that_hears_nothing_is_asked_again(monkeypatch, loud, runs):
    monkeypatch.setattr(manifest, "missing_files", lambda m: [])

    class Net:
        id, style, vocab, blank, sep, bert = "mms-fa", "roman", {"a": 1}, 0, None, False

        def __init__(self, device):
            self.device = device

        def emissions(self, x, ctx):
            y = np.full((50, 2), -9.0, np.float32)
            y[:, 0 if self.device == "mps" else 1] = 0
            return y

    x, rt = np.full(16000, loud, np.float32), Rt(Net)
    work = align.listened(x, Ctx())
    h = align.on_aligner(rt, "en", {}, Ctx(), "mms-fa", work, x)
    assert len(rt.at) == runs and h.logp[0].argmax() == runs - 1


def test_what_the_gpu_cannot_do_goes_to_the_cpu():
    """Set before torch is loaded, and only on a Mac."""
    import subprocess

    code = (
        "import sys, os; sys.platform = sys.argv[1]; import kara_worker;"
        "print(os.environ.get('PYTORCH_ENABLE_MPS_FALLBACK'), 'torch' in sys.modules)"
    )
    env = {k: v for k, v in os.environ.items() if k != "PYTORCH_ENABLE_MPS_FALLBACK"}
    env["PYTHONPATH"] = os.path.dirname(os.path.dirname(os.path.abspath(R.__file__)))
    ask = lambda p: subprocess.run(
        [sys.executable, "-c", code, p], capture_output=True, text=True, env=env, check=True
    ).stdout.split()
    assert ask("darwin") == ["1", "False"] and ask("win32") == ["None", "False"]
