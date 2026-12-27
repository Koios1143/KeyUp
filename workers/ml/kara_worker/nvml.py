"""Free memory as the driver sees it.

On Windows, CUDA reports the memory this process could get, ignoring what other programs hold.
Taking that much makes the driver move memory to system RAM, which is several times slower.
"""

from __future__ import annotations

import ctypes
import functools
import logging
import os

log = logging.getLogger("kara.nvml")


class _Memory(ctypes.Structure):
    _fields_ = [
        ("total", ctypes.c_ulonglong),
        ("free", ctypes.c_ulonglong),
        ("used", ctypes.c_ulonglong),
    ]


@functools.lru_cache(maxsize=4)
def _device(uuid: str):
    try:
        if os.name == "nt":
            lib = ctypes.WinDLL(
                os.path.join(os.environ.get("SystemRoot", r"C:\Windows"), "System32", "nvml.dll")
            )
        else:
            lib = ctypes.CDLL("libnvidia-ml.so.1")
        handle = ctypes.c_void_p()
        if lib.nvmlInit_v2() or lib.nvmlDeviceGetHandleByUUID(uuid.encode(), ctypes.byref(handle)):
            return None
        return lib, handle
    except (OSError, AttributeError) as e:
        log.info("NVML is not available: %s", e)
        return None


def free_bytes(uuid: str) -> int | None:
    """Free memory of the GPU with this id (`GPU-…`), or None if the driver does not tell."""
    device = _device(uuid)
    if device is None:
        return None
    lib, handle = device
    memory = _Memory()
    return None if lib.nvmlDeviceGetMemoryInfo(handle, ctypes.byref(memory)) else memory.free
