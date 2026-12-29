"""Device choice, the free-VRAM gate, and the loaded models.

`cuda` is an NVIDIA card. `mps` is the GPU of a Mac with Apple silicon, which shares the memory of
the computer: nothing waits for free memory there, and what fails on it is done again on the
processor, see `on_device`.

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

import numpy as np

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
MPS_KEEP_MB = 5 * 1024  # memory of a Mac that is left to the system and the program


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


def _mps_present() -> bool:
    """A Mac with Apple silicon and macOS 14 or later. KARAOKE_MPS=0 turns its GPU off."""
    if (os.environ.get("KARAOKE_MPS") or "").strip().lower() in ("0", "off", "false", "no"):
        return False
    mps = getattr(getattr(torch(), "backends", None), "mps", None)
    return mps is not None and mps.is_available()


def mps_counts_right() -> bool:
    """Compares a few small operations with the processor. Some GPUs return wrong numbers without
    any error, such as those of virtual Macs (pytorch/pytorch#192934)."""
    t = torch()
    f, g = t.nn.functional, t.Generator().manual_seed(0)
    x, w, b = (t.randn(*s, generator=g) for s in ((2, 64, 128), (384, 128), (384,)))

    def work(d: str) -> list:
        y = f.linear(x.to(d), w.to(d), b.to(d))
        q = f.normalize(y, dim=-1).view(2, 64, 6, 64).transpose(1, 2)
        z = f.scaled_dot_product_attention(q, q, q)
        c = f.conv1d(y, w.to(d)[:64, None, :9], padding=4, groups=64)
        s = t.stft(
            x.to(d).reshape(2, -1), 512, 128, window=t.hann_window(512).to(d), return_complex=True
        )
        return [v.float().cpu() for v in (y, z, c, t.view_as_real(s))]

    try:
        with t.inference_mode():
            pairs = list(zip(work("cpu"), work("mps")))
        ok = all(bool(((a - b).abs().max() <= 1e-3 * a.abs().max())) for a, b in pairs)
    except Exception as e:
        log.warning("the Apple GPU does not work: %s: %s", type(e).__name__, e)
        return False
    if not ok:
        log.warning("the Apple GPU returns wrong numbers")
    return ok


_mps_right: bool | None = None  # what `mps_counts_right` said


class Runtime:
    def __init__(self) -> None:
        self._distrusted: set[str] = set()  # models that failed on the Apple GPU only
        self._models: dict[str, Any] = {}
        self._family: str | None = None
        self._cpu: dict[str, Any] = {}  # tiny helpers that never use the GPU

    # -- device ----------------------------------------------------------
    @staticmethod
    def cuda() -> bool:
        return torch().cuda.is_available()

    @staticmethod
    def mps() -> bool:
        global _mps_right
        if not _mps_present():
            return False
        if _mps_right is None:
            _mps_right = mps_counts_right()
        return _mps_right

    @classmethod
    def vram(cls) -> tuple[int, int]:
        """(free, total) in MB. Memory this process has cached but not used counts as free."""
        t = torch()
        if not cls.cuda():
            most = t.mps.recommended_max_memory()
            total = min(most, _mps_share() or most // 2)
            return max(0, total - t.mps.current_allocated_memory()) >> 20, total >> 20
        free, total = t.cuda.mem_get_info()
        uuid = getattr(t.cuda.get_device_properties(t.cuda.current_device()), "uuid", None)
        seen = free_bytes(f"GPU-{uuid}") if uuid else None
        if seen is not None:
            free = min(free, seen)
        idle = t.cuda.memory_reserved() - t.cuda.memory_allocated()
        return (free + idle) >> 20, total >> 20

    def device(self, model_id: str, params: dict, ctx: Ctx) -> str:
        """`cuda`, `mps` or `cpu`. params: device = auto|cuda|mps|cpu, wait_vram_s = how long to wait
        for memory, force_vram = start however little is free."""
        want = params.get("device") or "auto"
        if want not in ("auto", "cuda", "mps", "cpu"):
            raise InvalidInput(f"unknown device: {want}")
        need, least = entry(model_id)["vram_mb"], entry(model_id).get("vram_min_mb")
        if want == "cpu" or need == 0:
            return "cpu"
        if want == "mps" or not self.cuda():
            if want == "cuda":
                raise GpuOutOfMemory("no CUDA device")
            return self._apple(model_id, least or need)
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

    def _apple(self, model_id: str, least: int) -> str:
        """`mps` if this model can run there. Free memory is not asked for: the processor would need
        the same memory, and macOS makes room by compressing what other programs hold."""
        e = entry(model_id)
        # ONNX Runtime has no use for the Apple GPU here, see docs/MODELS.md.
        onnx = any(
            n.endswith(".onnx")
            for f in e.get("files", ())
            for n in (f["path"], *(f.get("provides") or ()))
        )
        have = self._models.get(model_id)
        # One that went to the processor stays there until the next song, or every step would load it
        # twice.
        moved = have is not None and have.device == "cpu"
        if onnx or moved or model_id in self._distrusted or not self.mps():
            return "cpu"
        if self._family != e["family"]:
            self.unload()
        free, total = self.vram()
        if free < least and have is None:
            self.unload()  # smaller models of the same family
            free, total = self.vram()
        if least > total:
            log.warning(
                "%s needs %d MB, the Apple GPU has %d; using the CPU", model_id, least, total
            )
            return "cpu"
        # A share of what Metal recommends; 0 would mean no limit.
        most = torch().mps.recommended_max_memory() >> 20
        torch().mps.set_per_process_memory_fraction(min(1.0, max(total, 1) / max(most, 1)))
        return "mps"

    def distrust(self, model_id: str) -> None:
        """Keeps a model away from the Apple GPU for as long as the process runs."""
        self._distrusted.add(model_id)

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
        elif _mps_right:
            t.mps.empty_cache()

    @property
    def loaded(self) -> list[str]:
        return list(self._models)


def _mps_share() -> int:
    """Bytes of a Mac's memory that models may take, as `apple_gpu` in hardware.rs has it. 0 if
    unknown."""
    try:
        ram = os.sysconf("SC_PHYS_PAGES") * os.sysconf("SC_PAGE_SIZE")
    except (AttributeError, OSError, ValueError):
        return 0
    return max(0, min(ram * 2 // 3, ram - (MPS_KEEP_MB << 20)))


def on_device(
    rt: Runtime,
    model_id: str,
    params: dict,
    ctx: Ctx,
    load: Callable[[str], Any],
    work: Callable[[Any], Any],
    check: Callable[[Any], str | None] | None = None,
) -> tuple[Any, str]:
    """(work(model), device), with the model on the best device.

    The Apple GPU is not trusted: when a model fails on it, runs out of memory, or when `check` says
    what is wrong with the result, the processor does the work once more. Its answer counts, whatever
    `check` thinks of it: a song can be without words. `work` must not keep the model.
    """
    device = rt.device(model_id, params, ctx)
    if device != "mps":
        return work(rt.get(model_id, device, load, ctx)), device
    full = False
    try:
        y = work(rt.get(model_id, device, load, ctx))
        why = check(y) if check else None
        if why is None:
            return y, device
    except Exception as e:
        # A missing file or a cancelled task is the same everywhere.
        if is_broken_install(e) or (
            isinstance(e, WorkerError) and not isinstance(e, (GpuOutOfMemory, ModelFailed))
        ):
            raise
        full = is_oom(e) or isinstance(e, GpuOutOfMemory)
        why = f"{type(e).__name__}: {str(e)[:300]}"
    # From here on nothing refers to the model or to the error with its frames.
    log.warning("%s on the Apple GPU: %s. The CPU does it again", model_id, why)
    rt.unload()
    y = work(rt.get(model_id, "cpu", load, ctx))
    if not full and (check is None or check(y) is None):
        rt.distrust(model_id)
    return y, "cpu"


def finite(y, device: str, what: str) -> None:
    """Stops a result of the Apple GPU that holds NaN or infinity, see `on_device`."""
    if device == "mps" and not np.isfinite(y).all():
        raise ModelFailed(f"{what}: the model returned invalid numbers")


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
    if device == "mps":
        return t.bfloat16  # from macOS 14 on all Apple chips; 16-bit floats overflow more easily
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
