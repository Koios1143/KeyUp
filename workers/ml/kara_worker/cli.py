"""Command line for people: python -m kara_worker.cli --help"""

from __future__ import annotations

import argparse
import json
import logging
import sys
import time
from pathlib import Path

from .context import Ctx
from .errors import WorkerError


def _show(msg: dict) -> None:
    if msg["event"] == "progress":
        n = f" {msg['done']}/{msg['total']}" if msg.get("total") else ""
        print(f"\r{msg['value']:6.1%}{n}   ", end="", file=sys.stderr, flush=True)
    else:
        print(f"\r{msg}", file=sys.stderr, flush=True)


def _read_lines(path: str) -> list[dict]:
    """A .json file with align's `lines`, an .lrc file, or plain text with one line per line."""
    import re

    from .text import tokenize

    s = Path(path).read_text("utf-8-sig")
    if path.lower().endswith(".json"):
        d = json.loads(s)
        return d["lines"] if isinstance(d, dict) else d
    out = []
    for raw in s.splitlines():
        stamps = re.findall(r"\[(\d+):(\d+(?:\.\d+)?)\]", raw)
        body = re.sub(r"\[[^\]]*\]|<[^>]*>", "", raw).strip()
        if body:
            for m, sec in stamps or [(None, None)]:
                out.append(
                    {
                        "text": body,
                        "tokens": [w for w, _, _ in tokenize(body)],
                        **({"start_ms": round((int(m) * 60 + float(sec)) * 1000)} if m else {}),
                    }
                )
    out.sort(key=lambda l: l.get("start_ms", 0))
    return [{"id": str(i), **l} for i, l in enumerate(out)]


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="kara_worker.cli", description="Karaoke ML worker")
    ap.add_argument("--device", choices=["auto", "cuda", "mps", "cpu"], default="auto")
    ap.add_argument(
        "--tier",
        choices=["max", "standard", "light", "commercial"],
        default="max",
        help="which default models to use",
    )
    ap.add_argument(
        "--wait-vram", type=float, default=0, metavar="S", help="wait up to S seconds for free VRAM"
    )
    ap.add_argument("-v", "--verbose", action="store_true")
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("probe", help="show device and installed models")
    c = sub.add_parser("models", help="list models, or download them")
    c.add_argument("ids", nargs="*")
    c.add_argument("--mirror")
    c = sub.add_parser("separate", help="split a song into stems")
    c.add_argument("input")
    c.add_argument("out")
    c.add_argument("--model")
    c.add_argument("--karaoke-model", help="lead/backing model, or 'none'")
    c = sub.add_parser("transcribe", help="recognise lyrics in separated vocals")
    c.add_argument("input")
    c.add_argument("--lang")
    c.add_argument("--model")
    c = sub.add_parser("align", help="time lyrics (.lrc, .txt or .json) against separated vocals")
    c.add_argument("input")
    c.add_argument("lyrics")
    c.add_argument("--lang", required=True)
    c.add_argument("--model")
    c = sub.add_parser("melody", help="pitch curve, notes and beats")
    c.add_argument("input")
    c.add_argument("--mix", help="full song, for the beats")
    c.add_argument("--note-model")
    c = sub.add_parser("detect", help="detect the sung language")
    c.add_argument("input")
    c.add_argument("--model")
    for s in sub.choices.values():
        s.add_argument(
            "-o", "--json", metavar="FILE", help="write the result here instead of stdout"
        )
    a = ap.parse_args(argv)
    for f in (sys.stdout, sys.stderr):
        if hasattr(f, "reconfigure"):
            f.reconfigure(encoding="utf-8", errors="replace")
    logging.basicConfig(
        stream=sys.stderr,
        level=logging.INFO if a.verbose else logging.WARNING,
        format="\r%(name)s: %(message)s",
    )

    from .manifest import installed, manifest
    from .methods import METHODS

    p: dict = {"device": a.device, "tier": a.tier, "wait_vram_s": a.wait_vram}
    if a.cmd == "models" and not a.ids:
        for m in manifest()["models"]:
            print(
                f"{'installed' if installed(m['id']) else '-':10}{m['id']:28}{m['bytes'] / 1e9:6.2f} GB  {m['license']}{'' if m['commercial_use'] else '  (non-commercial or unclear)'}"
            )
        return 0
    method = {"models": "ensure_models", "detect": "detect_language"}.get(a.cmd, a.cmd)
    if a.cmd == "models":
        p |= {"ids": a.ids, "mirror": a.mirror}
    elif a.cmd == "separate":
        k = a.karaoke_model or manifest()["defaults"].get(a.tier, {}).get("separation.karaoke")
        p |= {
            "input": a.input,
            "out_dir": a.out,
            "model": a.model,
            "karaoke_model": None if k == "none" else k,
        }
    elif a.cmd != "probe":
        p |= {"input": a.input, "model": a.model if "model" in a else None}
        if a.cmd == "align":
            p |= {"lang": a.lang, "lines": _read_lines(a.lyrics)}
        elif a.cmd == "transcribe":
            p |= {"lang": a.lang}
        elif a.cmd == "melody":
            p |= {"mix": a.mix, "note_model": a.note_model}
    t0 = time.monotonic()
    try:
        r = METHODS[method](p, Ctx(_show))
    except (WorkerError, OSError) as e:
        print(f"\n{getattr(e, 'code', 'error')}: {e}", file=sys.stderr)
        return 1
    print(f"\r{time.monotonic() - t0:.1f} s          ", file=sys.stderr)
    out = json.dumps(r, ensure_ascii=False, indent=None if a.cmd == "melody" else 1)
    if a.json:
        Path(a.json).write_text(out, "utf-8")
    else:
        print(out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
