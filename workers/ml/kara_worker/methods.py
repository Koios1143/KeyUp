"""The protocol's methods."""

from __future__ import annotations

import os
import platform
import sys
from typing import Callable

from .context import Ctx
from .errors import InvalidInput

os.environ.setdefault("HF_HUB_OFFLINE", "1")  # models come from ensure_models only
os.environ.setdefault("TRANSFORMERS_OFFLINE", "1")
os.environ.setdefault("HF_HUB_DISABLE_TELEMETRY", "1")
os.environ.setdefault("TRANSFORMERS_NO_ADVISORY_WARNINGS", "1")
os.environ.setdefault("HF_HUB_DISABLE_PROGRESS_BARS", "1")
os.environ.setdefault("TRANSFORMERS_VERBOSITY", "error")
os.environ.setdefault("TOKENIZERS_PARALLELISM", "false")

_runtime = None


def runtime():
    global _runtime
    if _runtime is None:
        from .runtime import Runtime, torch

        n = int(os.environ.get("KARAOKE_THREADS") or 0)
        torch().set_num_threads(
            n or max(1, min(12, (os.cpu_count() or 4) * 2 // 3))
        )  # leave room for playback
        _runtime = Runtime()
    return _runtime


def probe(p: dict, ctx: Ctx) -> dict:
    from . import __version__
    from .manifest import installed, manifest, models_dir
    from .runtime import torch

    t, cuda = torch(), torch().cuda.is_available()
    mps = not cuda and runtime().mps()
    free, total = runtime().vram() if cuda or mps else (0, 0)
    return {
        "torch": t.__version__,
        "cuda": cuda,
        "mps": mps,
        "device": t.cuda.get_device_name() if cuda else platform.processor() or platform.machine(),
        "vram_total_mb": total,
        "vram_free_mb": free,
        "worker": __version__,
        "python": sys.version.split()[0],
        "models_dir": str(models_dir()),
        "installed": [m["id"] for m in manifest()["models"] if installed(m["id"])],
        "loaded": runtime().loaded,
    }


def ensure_models(p: dict, ctx: Ctx) -> dict:
    from .download import ensure

    ids = p.get("ids")
    if not isinstance(ids, list) or not all(isinstance(i, str) for i in ids):
        raise InvalidInput("ids is a list of model ids")
    return {"paths": ensure(ids, ctx, p.get("mirror"))}


def _forget() -> None:
    if m := sys.modules.get(f"{__package__}.tasks.align"):
        m.forget()


def unload(p: dict, ctx: Ctx) -> dict:
    _forget()
    if _runtime is not None:
        _runtime.unload()
    return {}


def _task(module: str, *needed: str, name: str | None = None) -> Callable[[dict, Ctx], dict]:
    def run(p: dict, ctx: Ctx) -> dict:
        import importlib

        for k in needed:
            if not p.get(k) and p.get(k) != []:
                raise InvalidInput(f"{k} is missing")
        ctx.progress(0.0)
        if module != "align":
            _forget()
        fn = getattr(importlib.import_module(f".tasks.{module}", __package__), name or module)
        return fn(runtime(), p, ctx)

    return run


METHODS: dict[str, Callable[[dict, Ctx], dict]] = {
    "probe": probe,
    "ensure_models": ensure_models,
    "separate": _task("separate", "input", "out_dir"),
    "split_voices": _task("voices", "input", "out_dir", name="split_voices"),
    "split_duet": _task("duet", "input", "lead", "out_dir", name="split_duet"),
    "transcribe": _task("transcribe", "input"),
    "align": _task("align", "input", "lines"),
    "score_readings": _task("align", "input", "lines", "choices", name="readings"),
    "melody": _task("melody", "input"),
    "detect_language": _task("detect", "input", name="detect_language"),
    "unload": unload,
}
