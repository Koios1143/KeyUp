import json
import os
import subprocess
import sys
import threading
import time
from pathlib import Path

import pytest

HERE = Path(__file__).parent


class Client:
    def __init__(self):
        env = {**os.environ, "PYTHONPATH": str(HERE.parent)}
        self.p = subprocess.Popen(
            [sys.executable, "-X", "utf8", "-u", str(HERE / "fake_worker.py")],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            env=env,
        )
        assert self.read() == {"event": "ready", "version": 1}

    def read(self):
        t = threading.Timer(20, self.p.kill)  # a missing reply fails the test instead of hanging it
        t.start()
        try:
            return json.loads(self.p.stdout.readline())
        finally:
            t.cancel()

    def send(self, **m):
        self.p.stdin.write(json.dumps(m).encode() + b"\n")
        self.p.stdin.flush()

    def result(self, rid):
        while True:
            m = self.read()
            if m.get("id") == rid and "event" not in m:
                return m


@pytest.fixture
def w():
    c = Client()
    yield c
    c.p.stdin.close()
    assert c.p.wait(10) == 0


def test_only_protocol_on_stdout(w):
    w.send(id=1, method="echo", params={"a": "é"})
    assert w.read() == {"id": 1, "event": "progress", "value": 0.5, "done": 1, "total": 2}
    assert w.read() == {"id": 1, "result": {"echo": {"a": "é"}, "text": "歌詞 가사"}}


@pytest.mark.parametrize(
    "kind,code",
    [
        ("oom", "gpu_out_of_memory"),
        ("missing", "model_missing"),
        ("bug", "internal"),
        ("torch", "gpu_out_of_memory"),
    ],
)
def test_errors(w, kind, code):
    w.send(id=1, method="fail", params={"kind": kind})
    assert w.result(1)["error"]["code"] == code
    w.send(id=2, method="echo")
    assert "result" in w.result(2)


def test_bad_requests(w):
    w.p.stdin.write(b"not json\n\n[1]\n")
    w.send(id=5, method="nope")
    w.send(id=6, method="echo", params=[1])
    w.send(method="echo")
    got = [w.read() for _ in range(5)]
    assert [m["id"] for m in got] == [None, None, 5, 6, None]
    assert all(m["error"]["code"] == "invalid_input" for m in got)


def test_stdin_does_not_block_libraries_or_children(w):
    w.send(id=1, method="native")
    assert w.result(1)["result"] == {"out": "0"}


def test_result_that_is_not_json(w):
    w.send(id=1, method="nan")
    assert w.result(1)["error"]["code"] == "internal"


def test_cancel_running_and_queued(w):
    w.send(id=1, method="slow")
    w.send(id=2, method="slow")
    assert w.read()["event"] == "progress"
    t = time.monotonic()
    w.send(id=3, method="cancel", params={"target": 2})
    w.send(id=4, method="cancel", params={"target": 1})
    seen = {}
    while len(seen) < 4:
        m = w.read()
        if "event" not in m:
            seen[m["id"]] = m
    assert time.monotonic() - t < 1.5
    assert seen[1]["error"]["code"] == seen[2]["error"]["code"] == "cancelled"
    assert seen[3]["result"] == seen[4]["result"] == {"cancelled": True}
    w.send(id=5, method="cancel", params={"target": 99})
    assert w.result(5)["result"] == {"cancelled": False}


def test_cancel_of_a_task_that_does_not_listen(w):
    w.send(id=1, method="deaf", params={"s": 2})
    time.sleep(0.2)
    t = time.monotonic()
    w.send(id=2, method="cancel", params={"target": 1})
    assert w.result(1)["error"]["code"] == "cancelled"
    assert time.monotonic() - t < 1.3
    w.send(id=1, method="echo")  # the id is free again and the late result is dropped
    assert w.result(1)["result"]["text"]


def test_duplicate_id_and_parallel_download(w):
    w.send(id=1, method="ensure_models")
    w.send(id=1, method="echo")
    w.send(id=2, method="echo")
    seen = []
    while len(seen) < 2:
        m = w.read()
        if "event" not in m:
            seen.append(m)
    assert (
        seen[0]["error"]["code"] == "invalid_input" and seen[1]["id"] == 2
    )  # not blocked by the download
    w.send(id=3, method="cancel", params={"target": 1})
