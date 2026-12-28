import hashlib
import http.server
import io
import json
import threading
import zipfile

import pytest

from kara_worker import download, manifest
from kara_worker.context import Ctx
from kara_worker.errors import Cancelled, ModelMissing, WorkerError

BLOB = bytes(range(256)) * 9000  # 2.3 MB


@pytest.fixture
def web(models, tmp_path, monkeypatch):
    z = io.BytesIO()
    with zipfile.ZipFile(z, "w") as f:
        f.writestr("top/a.txt", "a")
        f.writestr("top/sub/b.txt", "b")
    files, seen = {"/r/one.bin": BLOB, "/pack.zip": z.getvalue()}, []

    class H(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            seen.append((self.path, self.headers.get("Range"), self.headers.get("User-Agent")))
            data = files.get(self.path)
            if data is None:
                return self.send_error(404)
            start = 0
            if r := self.headers.get("Range"):
                start = int(r.split("=")[1].rstrip("-"))
                self.send_response(206)
                self.send_header("Content-Range", f"bytes {start}-{len(data) - 1}/{len(data)}")
            else:
                self.send_response(200)
            self.send_header("Content-Length", str(len(data) - start))
            self.end_headers()
            self.wfile.write(data[start:])

        def log_message(self, *a):
            pass

    s = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
    threading.Thread(target=s.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{s.server_port}"
    m = {
        "version": 1,
        "defaults": {"max": {}},
        "models": [
            {
                "id": "one",
                "tasks": [],
                "files": [
                    {
                        "path": "one.bin",
                        "url": "https://huggingface.co/r/one.bin",
                        "bytes": len(BLOB),
                        "sha256": hashlib.sha256(BLOB).hexdigest(),
                    }
                ],
            },
            {
                "id": "pack",
                "tasks": [],
                "files": [
                    {
                        "path": "pack.zip",
                        "url": base + "/pack.zip",
                        "bytes": len(files["/pack.zip"]),
                        "sha256": hashlib.sha256(files["/pack.zip"]).hexdigest(),
                        "extract": "zip",
                        "provides": ["a.txt", "sub/b.txt"],
                    }
                ],
            },
        ],
    }
    p = tmp_path / "manifest.json"
    p.write_text(json.dumps(m))
    monkeypatch.setenv("KARAOKE_MANIFEST", str(p))
    manifest.manifest.cache_clear()
    yield base, files, seen, models
    s.shutdown()


def test_mirror_hash_and_progress(web):
    base, _, seen, root = web
    ev = []
    got = download.ensure(["one", "pack"], Ctx(ev.append), mirror=base)
    assert (root / "one/one.bin").read_bytes() == BLOB
    assert (root / "pack/sub/b.txt").read_text() == "b" and not (root / "pack/pack.zip").exists()
    assert set(got) == {"one", "pack"} and manifest.installed("one") and manifest.installed("pack")
    assert ev[-1]["value"] == 1.0
    assert all(ua == "karaoke/0.1" for _, _, ua in seen)
    n = len(seen)
    download.ensure(["one", "pack"], Ctx(), mirror=base)
    assert len(seen) == n  # nothing to do


def test_resume(web):
    base, _, seen, root = web
    (root / "one").mkdir(parents=True)
    (root / "one/one.bin.part").write_bytes(BLOB[:1_000_000])
    download.ensure(["one"], Ctx(), mirror=base)
    assert seen[0][1] == "bytes=1000000-"
    assert (root / "one/one.bin").read_bytes() == BLOB


def test_corrupt_download_is_rejected(web):
    base, files, _, root = web
    files["/r/one.bin"] = b"x" * len(BLOB)
    with pytest.raises(WorkerError):
        download.ensure(["one"], Ctx(), mirror=base)
    assert not (root / "one/one.bin").exists()


def test_missing_file_and_cancel(web):
    base, files, _, root = web
    del files["/r/one.bin"]
    with pytest.raises(WorkerError):
        download.ensure(["one"], Ctx(), mirror=base)
    c = threading.Event()
    c.set()
    with pytest.raises(Cancelled):
        download.ensure(["one"], Ctx(cancel=c), mirror=base)


def test_require_names_the_model(models):
    with pytest.raises(ModelMissing) as e:
        manifest.require("rmvpe")
    assert e.value.data == {"ids": ["rmvpe"]}


def test_shipped_manifest():
    manifest.manifest.cache_clear()
    d = manifest.manifest()
    for tier, tasks in d["defaults"].items():
        for task, mid in tasks.items():
            if mid:
                assert task in d["by_id"][mid]["tasks"], (tier, task, mid)
            if tier == "commercial" and mid:
                assert d["by_id"][mid]["commercial_use"] is True
    assert all(
        task in d["by_id"][i]["tasks"] for task, ids in d["second_opinions"].items() for i in ids
    )
    for m in d["models"]:
        assert m["bytes"] == sum(f["bytes"] for f in m["files"])
        assert m["license"] and m["homepage"].startswith("https://")
        for f in m["files"]:
            assert f["url"].startswith("https://") and ".." not in f["path"]
