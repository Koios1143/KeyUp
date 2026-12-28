"""Runs the whole chain on one song and reports time and peak VRAM per step.

python bench/chain.py song.mp3 out_dir --lang ja [--start 10 --length 60] [--device cuda] [--only separate,melody]
"""

import argparse
import json
import sys
import threading
import time
from pathlib import Path

import numpy as np
import soundfile as sf

from kara_worker import audio
from kara_worker.context import Ctx
from kara_worker.methods import METHODS, runtime
from kara_worker.runtime import torch

sys.stdout.reconfigure(encoding="utf-8")
ap = argparse.ArgumentParser()
ap.add_argument("input"), ap.add_argument("out")
(
    ap.add_argument("--lang"),
    ap.add_argument("--start", type=float, default=0),
    ap.add_argument("--length", type=float),
)
(
    ap.add_argument("--device", default="auto"),
    ap.add_argument("--only"),
    ap.add_argument("--asr"),
    ap.add_argument("--aligner"),
    ap.add_argument("--sep"),
    ap.add_argument("--karaoke", default="bs-roformer-karaoke-anvuew"),
)
a = ap.parse_args()
out = Path(a.out)
out.mkdir(parents=True, exist_ok=True)
song = Path(a.input)
if a.start or a.length:
    x, sr = audio.read(song)
    i = int(a.start * sr)
    x = x[:, i : i + int(a.length * sr) if a.length else None]
    song = out / "clip.flac"
    sf.write(song, x.T, sr)
seconds = sf.info(str(song)).duration
rt, t = runtime(), torch()
cuda = t.cuda.is_available()
only = (
    a.only.split(",")
    if a.only
    else ["separate", "detect_language", "transcribe", "align", "melody"]
)


def step(name, **p):
    if name not in only:
        f = out / f"{name}.json"
        return json.loads(f.read_text("utf-8")) if f.exists() else None
    if cuda:
        rt.unload()
    # ONNX Runtime does not show up in torch's counters, so the whole card is sampled. Other
    # programs that allocate meanwhile are counted too.
    low, stop = [0], threading.Event()
    free0 = t.cuda.mem_get_info()[0] if cuda else 0

    def sample():
        low[0] = free0
        while not stop.wait(0.05):
            low[0] = min(low[0], t.cuda.mem_get_info()[0])

    if cuda:
        threading.Thread(target=sample, daemon=True).start()
    loads = []
    get = rt.get
    rt.get = lambda *k: (lambda t0, m: (loads.append(time.perf_counter() - t0), m)[1])(
        time.perf_counter(), get(*k)
    )
    t0 = time.perf_counter()
    try:
        r = METHODS[name](
            {
                "device": a.device,
                **{k: str(v) if isinstance(v, Path) else v for k, v in p.items() if v is not None},
            },
            Ctx(),
        )
    finally:
        rt.get = get
        stop.set()
    dt = time.perf_counter() - t0
    peak = (free0 - low[0]) >> 20
    print(
        json.dumps(
            {
                "step": name,
                "audio_s": round(seconds, 1),
                "total_s": round(dt, 1),
                "load_s": round(sum(loads), 1),
                "x_realtime": round(seconds / max(dt - sum(loads), 1e-6), 1),
                "vram_peak_mb": peak,
                "model": r.get("model") or r.get("note_model") or r.get("models"),
            }
        ),
        flush=True,
    )
    (out / f"{name}.json").write_text(json.dumps(r, ensure_ascii=False), "utf-8")
    return r


step(
    "separate",
    input=song,
    out_dir=out,
    model=a.sep,
    karaoke_model=None if a.karaoke == "none" else a.karaoke,
)
vocals, lead = out / "vocals.flac", out / "lead.flac"
if not lead.exists():
    lead = vocals
r = step("detect_language", input=vocals)
if r and "detect_language" in only:
    print("detected", r["lang"], r["confidence"])
h = step("transcribe", input=lead, lang=a.lang, model=a.asr)
if h and "transcribe" in only:
    print(
        "heard",
        h["lang"],
        len(h["segments"]),
        "lines,",
        sum(len(s["tokens"]) for s in h["segments"]),
        "tokens, mean confidence",
        round(float(np.mean([s["confidence"] for s in h["segments"]] or [0])), 3),
    )
lines = [
    {
        "id": str(i),
        "text": s["text"],
        "tokens": [w["text"] for w in s["tokens"]],
        "start_ms": s["start_ms"],
        "end_ms": s["end_ms"],
    }
    for i, s in enumerate((h or {"segments": []})["segments"])
]
if lines:
    al = step(
        "align", input=lead, lang=(h or {}).get("lang") or a.lang, lines=lines, model=a.aligner
    )
    if al and "align" in only:
        d = [
            abs(x["start_ms"] - y["start_ms"])
            for s, l in zip(h["segments"], al["lines"])
            for x, y in zip(s["tokens"], l["tokens"])
        ]
        c = [y["confidence"] for l in al["lines"] for y in l["tokens"]]
        print(
            "aligned",
            len(c),
            "tokens, mean confidence",
            round(float(np.mean(c)), 3),
            "median difference from recogniser times",
            int(np.median(d)),
            "ms",
        )
m = step("melody", input=lead, mix=song)
if m and "melody" in only:
    f0 = np.array(m["f0"]["cents"])
    print(
        "melody",
        len(m["notes"]),
        "notes, voiced",
        round(float((f0 > 0).mean()), 2),
        "median MIDI",
        float(np.median(f0[f0 > 0]) / 100) if (f0 > 0).any() else None,
        "bpm",
        m["bpm"],
        len(m["beats_ms"]),
        "beats",
    )
