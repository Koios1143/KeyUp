"""Model downloads: resumable, verified, cancellable."""

from __future__ import annotations

import hashlib
import shutil
import ssl
import urllib.error
import urllib.request
import zipfile
from pathlib import Path

from .context import Ctx
from .errors import DiskFull, InvalidInput, ModelFailed, Offline
from .manifest import entry, missing_files, model_path

HF = "https://huggingface.co"
CHUNK = 1 << 20
RETRIES = 6


def _tls() -> ssl.SSLContext:
    import truststore

    return truststore.SSLContext(ssl.PROTOCOL_TLS_CLIENT)  # verify with the operating system


def _mirrored(url: str, mirror: str | None) -> str:
    if mirror and url.startswith(HF + "/"):
        if not mirror.startswith(("https://", "http://")):
            raise InvalidInput("mirror must be an http(s) URL")
        return mirror.rstrip("/") + url[len(HF) :]
    return url


def _unpack(archive: Path, root: Path, provides: list[str]) -> None:
    with zipfile.ZipFile(archive) as z:
        names = [n for n in z.namelist() if not n.endswith("/")]
        tops = {n.split("/", 1)[0] for n in names}
        strip = len(tops) == 1 and all("/" in n for n in names)
        base = root.resolve()
        for n in names:
            rel = n.split("/", 1)[1] if strip else n
            out = (root / rel).resolve()
            if not out.is_relative_to(base):
                raise ModelFailed(f"unsafe path in archive: {n}")
            out.parent.mkdir(parents=True, exist_ok=True)
            tmp = out.with_name(out.name + ".part")
            with z.open(n) as src, tmp.open("wb") as dst:
                shutil.copyfileobj(src, dst, CHUNK)
            tmp.replace(out)
    if gone := [p for p in provides if not (root / p).is_file()]:
        raise ModelFailed(f"archive lacks {gone}")


def fetch(url: str, dest: Path, size: int, sha256: str | None, ctx: Ctx, on_bytes) -> None:
    """Download to dest. A dest.part file left by an earlier run is continued.
    `on_bytes(n)` gets the number of bytes of this file present so far."""
    part = dest.with_name(dest.name + ".part")
    part.parent.mkdir(parents=True, exist_ok=True)
    tls, bad, tries = _tls(), 0, 0
    while True:
        ctx.check()
        have = part.stat().st_size if part.exists() else 0
        if have > size:
            part.unlink()
            have = 0
        digest = hashlib.sha256()
        if have:
            with part.open("rb") as f:
                while b := f.read(CHUNK):
                    digest.update(b)
                    ctx.check()
        on_bytes(have)
        try:
            if have < size:
                head = {"User-Agent": "karaoke/0.1", "Accept-Encoding": "identity"}
                if have:
                    head["Range"] = f"bytes={have}-"
                with urllib.request.urlopen(
                    urllib.request.Request(url, headers=head), timeout=30, context=tls
                ) as r:
                    if have and r.status != 206:  # the server ignored the range
                        have, digest = 0, hashlib.sha256()
                    with part.open("ab" if have else "wb") as f:
                        while b := r.read(CHUNK):
                            f.write(b)
                            digest.update(b)
                            have += len(b)
                            tries = 0
                            on_bytes(have)
                            ctx.check()
            if have < size:
                raise ConnectionError(f"connection closed at {have} of {size} bytes")
            if have == size and (not sha256 or digest.hexdigest() == sha256):
                part.replace(dest)
                return
            part.unlink()
            bad += 1
            if bad >= 2:
                raise ModelFailed(f"{dest.name}: checksum mismatch")
        except urllib.error.HTTPError as e:
            if e.code == 416:
                part.unlink(missing_ok=True)
            elif e.code in (401, 403, 404, 410):
                raise Offline(f"{dest.name}: HTTP {e.code}") from None
            tries += 1
            if tries > RETRIES:
                raise Offline(f"{dest.name}: HTTP {e.code}") from None
        except (urllib.error.URLError, ConnectionError, TimeoutError, ssl.SSLError) as e:
            tries += 1
            if tries > RETRIES:
                raise Offline(f"{dest.name}: {getattr(e, 'reason', e)}") from None
        if tries:
            ctx.sleep(min(2**tries, 30))


def ensure(ids: list[str], ctx: Ctx, mirror: str | None = None) -> dict[str, str]:
    """Download whatever is missing. Returns id -> folder. Progress counts in MB."""
    todo = [(m, f) for m in (entry(i) for i in dict.fromkeys(ids)) for f in missing_files(m)]
    total = sum(f["bytes"] for _, f in todo)
    if todo:
        root = model_path(todo[0][0]["id"]).parent
        root.mkdir(parents=True, exist_ok=True)
        partial = sum(
            p.stat().st_size
            for m, f in todo
            if (p := model_path(m["id"]) / (f["path"] + ".part")).exists()
        )
        largest_zip = max((f["bytes"] for _, f in todo if "extract" in f), default=0)
        need = total - partial + largest_zip * 2 + (200 << 20)
        if (free := shutil.disk_usage(root).free) < need:
            raise DiskFull(
                f"need {need >> 20} MB, {free >> 20} MB free",
                needed_mb=need >> 20,
                free_mb=free >> 20,
            )
    done = 0
    for m, f in todo:
        root = model_path(m["id"])
        dest = root / f["path"]
        fetch(
            _mirrored(f["url"], mirror),
            dest,
            f["bytes"],
            f.get("sha256"),
            ctx,
            lambda n: ctx.progress((done + n) / total, (done + n) >> 20, total >> 20),
        )
        if f.get("extract") == "zip":
            _unpack(dest, root, f["provides"])
            dest.unlink()
        done += f["bytes"]
        ctx.progress(done / total, done >> 20, total >> 20)
    return {i: str(model_path(i)) for i in ids}


def remove(model_id: str) -> None:
    shutil.rmtree(model_path(entry(model_id)["id"]), ignore_errors=True)
