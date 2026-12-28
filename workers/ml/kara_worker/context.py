"""Progress reporting and cooperative cancellation for one task."""

from __future__ import annotations

import threading
import time
from typing import Callable

from .errors import Cancelled


class Ctx:
    """Pass one per task. `sub` maps a stage onto a slice of the parent's 0-1 range."""

    def __init__(
        self, emit: Callable[[dict], None] | None = None, cancel: threading.Event | None = None
    ):
        self._emit, self.cancel_event = emit, cancel or threading.Event()
        self._lo, self._hi, self._last = 0.0, 1.0, [0.0, -1.0]

    def check(self) -> None:
        if self.cancel_event.is_set():
            raise Cancelled()

    def sub(self, lo: float, hi: float) -> Ctx:
        c = Ctx.__new__(Ctx)
        c._emit, c.cancel_event, c._last = self._emit, self.cancel_event, self._last
        w = self._hi - self._lo
        c._lo, c._hi = self._lo + lo * w, self._lo + hi * w
        return c

    def progress(self, value: float, done: int | None = None, total: int | None = None) -> None:
        """At most ten events per second; never goes backwards."""
        self.check()
        v = max(self._last[1], self._lo + min(max(value, 0.0), 1.0) * (self._hi - self._lo))
        now = time.monotonic()
        if self._emit and (now - self._last[0] >= 0.1 or (v >= 1.0 > self._last[1])):
            self._last[:] = [now, v]
            self._emit({"event": "progress", "value": round(v, 4), "done": done, "total": total})

    def pulse(self) -> None:
        """Repeats the last progress value."""
        if self._emit:
            self._emit(
                {
                    "event": "progress",
                    "value": round(max(self._last[1], 0.0), 4),
                    "done": None,
                    "total": None,
                }
            )

    def event(self, name: str, **data) -> None:
        if self._emit:
            self._emit({"event": name, **data})

    def sleep(self, seconds: float) -> None:
        if self.cancel_event.wait(seconds):
            raise Cancelled()
