"""Errors that cross the protocol. Codes are the snake_case names of kara_core::ErrorCode."""

from __future__ import annotations

import errno


class WorkerError(Exception):
    code = "internal"

    def __init__(self, message: str, **data):
        super().__init__(message)
        self.data = data


class InvalidInput(WorkerError):
    code = "invalid_input"


class NotFound(WorkerError):
    code = "not_found"


class UnsupportedFormat(WorkerError):
    code = "unsupported_format"


class ModelMissing(WorkerError):
    code = "model_missing"


class ModelFailed(WorkerError):
    code = "model_failed"


class GpuOutOfMemory(WorkerError):
    code = "gpu_out_of_memory"


class DiskFull(WorkerError):
    code = "disk_full"


class Offline(WorkerError):
    code = "offline"


class Cancelled(WorkerError):
    code = "cancelled"

    def __init__(self, message: str = "cancelled", **data):
        super().__init__(message, **data)


class EnvironmentBroken(WorkerError):
    """Not an ErrorCode: tells the Rust side to install the environment again."""

    code = "environment_broken"


def is_broken_install(e: BaseException) -> bool:
    """A package is gone or its libraries do not load, for example after a virus scanner removed a file."""
    missing_dll = isinstance(e, OSError) and getattr(e, "winerror", None) in (126, 127, 193, 1114)
    return isinstance(e, ImportError) or missing_dll


def is_oom(e: BaseException) -> bool:
    text = str(e).lower()
    if type(e).__module__.startswith("onnxruntime"):
        return any(
            k in text
            for k in ("smaller than requested bytes", "failed to allocate memory", "out of memory")
        )
    return type(e).__name__ == "OutOfMemoryError" or (
        isinstance(e, RuntimeError)
        and any(
            k in text
            for k in (
                "out of memory",
                # Metal: one buffer beyond the limit, and a command that found no memory.
                "invalid buffer size",
                "callbackerroroutofmemory",
                "insufficient memory",
            )
        )
    )


def describe(e: BaseException) -> dict:
    """The `error` object of a protocol reply."""
    if isinstance(e, WorkerError):
        return {"code": e.code, "message": str(e), **({"data": e.data} if e.data else {})}
    if is_broken_install(e):
        return {"code": EnvironmentBroken.code, "message": f"{type(e).__name__}: {e}"}
    if is_oom(e):
        return {"code": "gpu_out_of_memory", "message": str(e).splitlines()[0]}
    if isinstance(e, MemoryError):
        return {"code": "model_failed", "message": "not enough system memory"}
    if isinstance(e, OSError) and (
        e.errno == errno.ENOSPC or getattr(e, "winerror", None) in (39, 112)
    ):
        return {"code": "disk_full", "message": str(e)}
    return {"code": "internal", "message": f"{type(e).__name__}: {e}"}
