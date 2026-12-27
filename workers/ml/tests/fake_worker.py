"""The real server with small fake methods, started by test_protocol.py as a child process."""

import os
import sys
import time

from kara_worker import server
from kara_worker.errors import GpuOutOfMemory, ModelMissing


def echo(p, ctx):
    print("a library prints to stdout")
    os.write(1, b"so does native code\n")
    ctx.progress(0.5, 1, 2)
    return {"echo": p, "text": "歌詞 가사"}


def slow(p, ctx):
    for i in range(1000):
        ctx.sleep(0.02)
        ctx.progress(i / 1000)
    return {}


def deaf(p, ctx):
    time.sleep(p.get("s", 3))  # never looks at the cancel flag
    return {"late": True}


def fail(p, ctx):
    raise {
        "oom": GpuOutOfMemory("x needs 9 MB", needed_mb=9),
        "missing": ModelMissing("gone", ids=["m"]),
        "bug": ValueError("boom"),
        "torch": RuntimeError("CUDA out of memory. Tried to allocate"),
    }[p["kind"]]


def native(p, ctx):
    """What numpy and torch do while loading: look at stdin from another thread."""
    import ctypes
    import subprocess

    if os.name == "nt":
        k = ctypes.windll.kernel32
        k.GetStdHandle.restype = ctypes.c_void_p
        k.GetFileType(ctypes.c_void_p(k.GetStdHandle(-10)))
    os.fstat(0)
    return {
        "out": subprocess.run(
            [sys.executable, "-c", "import sys; print(len(sys.stdin.read()))"],
            capture_output=True,
            text=True,
        ).stdout.strip()
    }


sys.modules["kara_worker.methods"] = type(sys)("kara_worker.methods")
sys.modules["kara_worker.methods"].METHODS = {
    "echo": echo,
    "slow": slow,
    "deaf": deaf,
    "fail": fail,
    "native": native,
    "ensure_models": slow,
    "nan": lambda p, c: {"v": float("nan")},
}
server.main()
