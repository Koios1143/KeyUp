"""Prepare the files of the website that are not in the repository (web/site/public/media).

The song needs lead.flac, backing.flac, instrumental.flac, original.flac, chart.json, f0.json and
cover.jpg, as found in an exported song folder. No song may be published without permission from
whoever owns it.
"""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np

OUT = Path(__file__).resolve().parent.parent / "web/site/public/media"
RATES = {"instrumental": "128k", "lead": "96k", "backing": "80k"}
STEMS = ("original", "lead", "backing", "instrumental")
BARS = 300


def ffmpeg(*args: object) -> bytes:
    cmd = ["ffmpeg", "-v", "error", "-y", *map(str, args)]
    return subprocess.run(cmd, check=True, capture_output=True).stdout


def data(song: Path, line: int) -> dict:
    """One real line for "from a link to a song", and the notes behind the title."""
    chart = json.loads((song / "chart.json").read_text("utf8"))
    lines, notes = chart["lines"], chart["notes"]
    a, b = lines[line]["start_ms"] - 180, lines[line]["end_ms"] + 180
    p, q = lines[line]["start_ms"] - 300, lines[line + 1]["end_ms"] + 300

    def within(lo: int, hi: int) -> list:
        return [
            [
                round((n["start_ms"] - lo) / (hi - lo), 4),
                round((n["end_ms"] - lo) / (hi - lo), 4),
                round(n["midi"]),
            ]
            for n in notes
            if n["start_ms"] >= lo and n["end_ms"] <= hi
        ]

    out: dict = {
        "ms": b - a,
        "tokens": [
            [
                t["text"],
                round((t["start_ms"] - a) / (b - a), 4),
                round((t["end_ms"] - a) / (b - a), 4),
                t.get("ruby"),
            ]
            for t in lines[line]["tokens"]
        ],
        "notes": within(a, b),
        "hero": {
            "ms": q - p,
            "notes": within(p, q),
            "lines": [
                [round((lines[i][k] - p) / (q - p), 4) for k in ("start_ms", "end_ms")]
                for i in (line, line + 1)
            ],
        },
        "wave": {},
    }
    for k in STEMS:
        cut = ("-ss", a / 1000, "-t", (b - a) / 1000, "-i", song / f"{k}.flac")
        raw = np.frombuffer(ffmpeg(*cut, "-ac", 1, "-ar", 16000, "-f", "f32le", "-"), "<f4")
        rms = [float(np.sqrt((x**2).mean())) for x in np.array_split(raw, BARS)]
        out["wave"][k] = [round(x / max(rms), 3) for x in rms]
        ffmpeg(
            *cut, "-map_metadata", -1, "-ac", 1, "-c:a", "aac", "-b:a", "96k", OUT / f"clip-{k}.m4a"
        )
    return out


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--song", type=Path, required=True)
    ap.add_argument("--video", type=Path, required=True, help="H.264 MP4, as long as the song")
    ap.add_argument("--film-en", type=Path, required=True)
    ap.add_argument("--film-zh", type=Path, required=True)
    ap.add_argument("--line", type=int, default=12)
    a = ap.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)

    def stem(k: str) -> None:
        src = ("-i", a.song / f"{k}.flac", "-map_metadata", -1, "-b:a", RATES[k])
        ffmpeg(*src, "-c:a", "libopus", OUT / f"{k}.ogg")
        # Older Safari cannot decode Ogg Opus.
        ffmpeg(*src, "-c:a", "aac", "-movflags", "+faststart", OUT / f"{k}.m4a")

    with ThreadPoolExecutor(3) as pool:
        list(pool.map(stem, RATES))
    for name in ("chart.json", "f0.json"):
        shutil.copyfile(a.song / name, OUT / name)
    ffmpeg("-i", a.song / "cover.jpg", "-vf", "scale=640:-1", "-q:v", 4, OUT / "cover.jpg")
    for src, name in ((a.video, "video"), (a.film_en, "film-en"), (a.film_zh, "film-zh")):
        if src.resolve() != (OUT / f"{name}.mp4").resolve():
            shutil.copyfile(src, OUT / f"{name}.mp4")
    text = json.dumps(data(a.song, a.line), ensure_ascii=False, separators=(",", ":"))
    (OUT / "landing.json").write_text(text, "utf8")
    print(sum(f.stat().st_size for f in OUT.iterdir()) // 1_000_000, "MB in", OUT)


if __name__ == "__main__":
    main()
