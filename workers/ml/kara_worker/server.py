"""JSON Lines over stdio. See docs/CONTRACTS.md section 5.

The main thread reads requests. Work runs on two lanes, so that a download does
not block a model: `io` for ensure_models, `work` for everything else, in order.
"""

from __future__ import annotations

import json
import logging
import os
import queue
import sys
import threading
import traceback
from typing import BinaryIO, Callable

from . import PROTOCOL
from .context import Ctx
from .errors import Cancelled, InvalidInput, describe

log = logging.getLogger("kara.server")
CANCEL_GRACE = 0.8  # a task that cannot stop sooner is reported cancelled and its result dropped
IO_METHODS = {"ensure_models"}


def take_stdout() -> BinaryIO:
    """Keep the real stdout for the protocol; everything else that prints goes to stderr."""
    sys.stdout.flush()
    fd = os.dup(1)
    os.dup2(2, 1)
    sys.stdout = sys.stderr
    return os.fdopen(fd, "wb", buffering=0)


def take_stdin() -> BinaryIO:
    """Move the protocol pipe to a private descriptor and leave an empty stdin behind.

    On Windows a pending read on a pipe blocks every other call on it, and native
    libraries look at the standard handles while they load: importing torch in a
    worker thread would wait for the next request. Child processes must not share it either.
    """
    fd = os.dup(0)
    nul = os.open(os.devnull, os.O_RDONLY)
    os.dup2(nul, 0)
    os.close(nul)
    sys.stdin = open(os.devnull, encoding="utf-8")
    return os.fdopen(fd, "rb")


class Server:
    def __init__(self, out: BinaryIO, methods: dict[str, Callable[[dict, Ctx], object]]):
        self.out, self.methods = out, methods
        self._wlock, self._lock = threading.Lock(), threading.Lock()
        self._live: dict[object, threading.Event] = {}
        self._lanes = {"io": queue.Queue(), "work": queue.Queue()}
        self._threads = [
            threading.Thread(target=self._run, args=(q,), daemon=True, name=n)
            for n, q in self._lanes.items()
        ]

    @staticmethod
    def _encode(msg: dict) -> bytes:
        return (
            json.dumps(msg, ensure_ascii=False, allow_nan=False, separators=(",", ":")).encode(
                "utf-8"
            )
            + b"\n"
        )

    def send(self, msg: dict) -> None:
        self._write(self._encode(msg))

    def _write(self, line: bytes) -> None:
        with self._wlock:
            view = memoryview(line)
            while view:
                view = view[self.out.write(view) :]

    def _finish(self, rid, owner: threading.Event, **reply) -> None:
        """Send the one final reply of a request; later ones are dropped."""
        line = self._encode(
            {"id": rid, **reply}
        )  # may fail, and then the request must stay open for the error
        with self._lock:
            if self._live.get(rid) is not owner:  # ids may be used again
                return
            del self._live[rid]
        self._write(line)

    def _emit(self, rid, owner: threading.Event, msg: dict) -> None:
        with self._lock:
            if self._live.get(rid) is not owner:
                return
        self.send({"id": rid, **msg})

    def _run(self, q: queue.Queue) -> None:
        while (job := q.get()) is not None:
            rid, method, params, cancel = job
            try:
                ctx = Ctx(lambda m: self._emit(rid, cancel, m), cancel)
                ctx.check()
                self._finish(rid, cancel, result=self.methods[method](params, ctx))
            except Cancelled as e:
                self._finish(rid, cancel, error=describe(e))
            except BaseException as e:  # noqa: BLE001 - the worker must survive anything
                if cancel.is_set():
                    self._finish(rid, cancel, error=describe(Cancelled()))
                else:
                    log.error("%s failed\n%s", method, traceback.format_exc())
                    self._finish(rid, cancel, error=describe(e))

    def _cancel(self, rid, params: dict) -> None:
        target = params.get("target")
        with self._lock:
            ev = self._live.get(target)
        if ev:
            ev.set()
            t = threading.Timer(
                CANCEL_GRACE, lambda: self._finish(target, ev, error=describe(Cancelled()))
            )
            t.daemon = True
            t.start()
        self.send({"id": rid, "result": {"cancelled": ev is not None}})

    def handle(self, line: bytes) -> None:
        rid = None
        try:
            try:
                msg = json.loads(line)
            except ValueError as e:
                raise InvalidInput(f"bad JSON: {e}") from None
            if not isinstance(msg, dict):
                raise InvalidInput("a request is an object")
            rid, method, params = msg.get("id"), msg.get("method"), msg.get("params") or {}
            if not isinstance(rid, (int, str)):
                rid = None
                raise InvalidInput("id is missing")
            if not isinstance(params, dict):
                raise InvalidInput("params is an object")
            if method == "cancel":
                return self._cancel(rid, params)
            if method not in self.methods:
                raise InvalidInput(f"unknown method: {method}")
            ev = threading.Event()
            with self._lock:
                if rid in self._live:
                    raise InvalidInput(f"id {rid} is in use")
                self._live[rid] = ev
            self._lanes["io" if method in IO_METHODS else "work"].put((rid, method, params, ev))
        except InvalidInput as e:
            self.send({"id": rid, "error": describe(e)})

    def serve(self, stdin: BinaryIO) -> None:
        for t in self._threads:
            t.start()
        self.send({"event": "ready", "version": PROTOCOL})
        for line in stdin:
            if line.strip():
                self.handle(line)
        with self._lock:  # stdin closed: the parent is gone
            for ev in self._live.values():
                ev.set()


def main() -> None:
    logging.basicConfig(
        stream=sys.stderr,
        level=os.environ.get("KARAOKE_LOG", "INFO").upper(),
        format="%(asctime)s %(levelname)s %(name)s: %(message)s",
    )
    out, requests = take_stdout(), take_stdin()
    from .methods import METHODS

    server = Server(out, METHODS)
    try:
        server.serve(requests)
    except (BrokenPipeError, KeyboardInterrupt):
        pass
    sys.stderr.flush()
    os._exit(0)  # a model may still be running in a thread
