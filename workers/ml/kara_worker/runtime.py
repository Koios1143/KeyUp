"""Device choice, the free-VRAM gate, and the loaded models.

One model family is kept at a time; loading another family releases the first.
Other programs are never touched: when they hold the memory the task reports
`gpu_out_of_memory` with the numbers, and the caller decides whether to wait.
"""

from __future__ import annotations

import contextlib
import gc
import logging
import os
import threading
import time
from typing import Any, Callable

from .context import Ctx
from .errors import (
    EnvironmentBroken,
    GpuOutOfMemory,
    InvalidInput,
    ModelFailed,
    WorkerError,
    is_broken_install,
    is_oom,
)
from .manifest import entry
from .nvml import free_bytes

log = logging.getLogger("kara.runtime")
RESERVE_MB = int(
    os.environ.get("KARAOKE_VRAM_RESERVE_MB") or 768
)  # left free for the desktop and playback
KEEP_ALL = {"separation", "melody"}  # small models that may stay together


def torch():
    import torch as t

    return t


def hf():
    import transformers

    transformers.utils.logging.disable_progress_bar()
    return transformers


@contextlib.contextmanager
def _heartbeat(ctx: Ctx, every: float = 10.0, limit: float = 1800.0):
    """Loading from a slow disk can take minutes without any progress; show that it is alive."""
    done = threading.Event()

    def beat():
        for _ in range(int(limit / every)):
            if done.wait(every):
                return
            ctx.pulse()

    threading.Thread(target=beat, daemon=True).start()
    try:
        yield
    finally:
        done.set()


class Runtime:
    def __init__(self) -> None:
        self._models: dict[str, Any] = {}
        self._family: str | None = None
        self._cpu: dict[str, Any] = {}  # tiny helpers that never use the GPU

    # -- device ----------------------------------------------------------
    @staticmethod
    def cuda() -> bool:
        return torch().cuda.is_available()

    @staticmethod
    def vram() -> tuple[int, int]:
        """(free, total) in MB. Memory this process has cached but not used counts as free."""
        t = torch()
        free, total = t.cuda.mem_get_info()
        uuid = getattr(t.cuda.get_device_properties(t.cuda.current_device()), "uuid", None)
        seen = free_bytes(f"GPU-{uuid}") if uuid else None
        if seen is not None:
            free = min(free, seen)
        idle = t.cuda.memory_reserved() - t.cuda.memory_allocated()
        return (free + idle) >> 20, total >> 20

    def device(self, model_id: str, params: dict, ctx: Ctx) -> str:
        """`cuda` or `cpu`. params: device = auto|cuda|cpu, wait_vram_s = how long to wait for memory,
        force_vram = start however little is free."""
        want = params.get("device") or "auto"
        if want not in ("auto", "cuda", "cpu"):
            raise InvalidInput(f"unknown device: {want}")
        need, least = entry(model_id)["vram_mb"], entry(model_id).get("vram_min_mb")
        if want == "cpu" or need == 0:
            return "cpu"
        if not self.cuda():
            if want == "cuda":
                raise GpuOutOfMemory("no CUDA device")
            return "cpu"
        loaded = self._models.get(model_id)
        least, force = least or need, bool(params.get("force_vram"))
        if loaded is not None and loaded.device == "cuda":
            self._limit(0, least)  # other programs may have come or gone since it was loaded
            return "cuda"
        if self._family and self._family != entry(model_id)["family"]:
            self.unload()
        limit = time.monotonic() + float(params.get("wait_vram_s") or 0)
        while True:
            free, total = self.vram()
            if free < least and self._models:
                self.unload()  # smaller models of the same family
                continue
            if free >= least or force:
                self._limit(least)
                return "cuda"
            if time.monotonic() >= limit or least > total:
                raise GpuOutOfMemory(
                    f"{model_id} needs {least} MB of free VRAM, {free} MB is free",
                    needed_mb=least,
                    free_mb=free,
                )
            ctx.event("waiting_for_gpu", needed_mb=least, free_mb=free)
            ctx.sleep(2)

    def _limit(self, more: int, least: int = 0) -> None:
        """A hard limit from what is free now: running out below it is recoverable, a full card upsets other programs.

        Work that comes in batches shrinks them to fit. The reserve is left alone unless the model then does not fit.
        If the user wants to start with too little, Windows moves memory of other programs out of the way.
        `more` is what the next model needs besides those that are loaded, `least` what a loaded one needs in all.
        """
        t = torch()
        free, total = self.vram()
        held = t.cuda.memory_allocated() >> 20
        t.cuda.set_per_process_memory_fraction(
            min(1.0, max(free - RESERVE_MB + held, more + held, least) / total)
        )

    # -- models ----------------------------------------------------------
    def get(self, model_id: str, device: str, load: Callable[[str], Any], ctx: Ctx) -> Any:
        """The loaded model, loading it if needed. Models expose `.device`."""
        have = self._models.get(model_id)
        if have is not None and have.device == device:
            return have
        family = entry(model_id)["family"]
        if self._family != family or family not in KEEP_ALL:
            self.unload()
        else:
            self._models.pop(model_id, None)
        ctx.check()
        t0 = time.monotonic()
        try:
            with _heartbeat(ctx):
                m = load(device)
        except (WorkerError, MemoryError):
            raise
        except Exception as e:
            self.unload()
            if is_broken_install(e):
                raise EnvironmentBroken(f"{model_id}: {type(e).__name__}: {e}") from e
            if is_oom(e):
                raise GpuOutOfMemory(f"{model_id}: out of memory while loading") from e
            raise ModelFailed(f"{model_id}: {type(e).__name__}: {e}") from e
        self._models[model_id], self._family = m, family
        log.info("loaded %s on %s in %.1f s", model_id, device, time.monotonic() - t0)
        ctx.check()
        return m

    def helper(self, model_id: str, load: Callable[[], Any]) -> Any:
        if model_id not in self._cpu:
            self._cpu[model_id] = load()
        return self._cpu[model_id]

    def unload(self) -> None:
        had = bool(self._models)
        self._models.clear()
        self._family = None
        if had:
            self.trim()

    @staticmethod
    def trim() -> None:
        gc.collect()
        t = torch()
        if t.cuda.is_available() and t.cuda.is_initialized():
            t.cuda.empty_cache()

    @property
    def loaded(self) -> list[str]:
        return list(self._models)


class Adaptive:
    """Runs work in batches and shrinks them when memory runs out.

    `sizes` goes from the largest to the smallest setting. `run` raises OOM to ask
    for the next one; when none is left the task fails with gpu_out_of_memory.
    """

    def __init__(self, sizes: list, what: str):
        self.sizes, self.what, self.i = sizes, what, 0

    @property
    def size(self):
        return self.sizes[self.i]

    def shrink(self, e: BaseException) -> None:
        if not is_oom(e):
            raise e
        if self.i + 1 >= len(self.sizes):
            raise GpuOutOfMemory(f"{self.what}: out of memory at the smallest setting") from None
        self.i += 1
        log.warning("%s: out of memory, retrying with %s", self.what, self.size)


def autocast(device: str):
    """Half precision on the GPU, nothing on the CPU."""
    t = torch()
    return t.autocast("cuda", dtype=half(device), enabled=device == "cuda")


def half(device: str):
    t = torch()
    if device != "cuda":
        return t.float32
    return t.bfloat16 if t.cuda.is_bf16_supported(including_emulation=False) else t.float16


def load_checkpoint(path) -> Any:
    """Loads a .ckpt/.pt/.pth.tar without running code from it."""
    import argparse

    t = torch()
    with t.serialization.safe_globals([argparse.Namespace]):
        return t.load(
            str(path),
            map_location="cpu",
            weights_only=True,
            mmap=t.serialization._is_zipfile(open(path, "rb")),
        )


def apply_weights(model, state: dict, ignore: tuple[str, ...] = ()) -> None:
    """Strict about missing weights; extra ones must match an `ignore` prefix."""
    r = model.load_state_dict(state, strict=False)
    extra = [k for k in r.unexpected_keys if not k.startswith(ignore)]
    if r.missing_keys or extra:
        raise ModelFailed(
            f"checkpoint does not fit: missing {r.missing_keys[:4]}, unexpected {extra[:4]}"
        )
