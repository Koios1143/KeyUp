"""Duets: one stem for the man and one for the woman.

Karaoke models keep both singers in "lead" when they are equally loud. This model tells them apart by the
voice itself. It also finds a "man" and a "woman" in harmonies, so a few excerpts decide first whether there
are two singers at all; other songs do not wait for the rest.
"""

from __future__ import annotations

import logging
from pathlib import Path

import numpy as np

from .. import audio
from ..context import Ctx
from ..dsp import fit_length, resample, rms_db
from ..manifest import resolve
from ..runtime import Adaptive, Runtime
from .separate import SR, _separator

log = logging.getLogger("kara.voices")
STEMS = ("male", "female")
SPOTS = 12
HOP_MS = 50

ALONE_DB, EQUAL_DB = 10.0, 6.0
# Shares of the sung time. The model also hears a man in low harmonies and in some notes of a woman, and splits a
# tenor by register; the real sign of two people is that they sing different notes at once, or take turns for long.
# In the only real duet at hand the rarer voice is alone for 12 %, both are there for 53 % and with different notes
# for 47 %. The nearest of twelve songs with one lead singer: 7, 12, 11 and 1, 20, 40.
# A man recorded twice, made from one take: 20, 55, 4.
ALONE, PRESENT, APART, TURNS = 0.08, 0.40, 0.10, 0.26


def _level(x: np.ndarray) -> np.ndarray:
    return rms_db(x.mean(axis=0), SR, HOP_MS, 2 * HOP_MS)


def _spots(mix: np.ndarray, sung: np.ndarray, size: int) -> list[int]:
    """Starts of excerpts, spread evenly over the time in which somebody sings."""
    step, n = SR * HOP_MS // 1000, size * 1000 // (SR * HOP_MS)
    count, out = np.cumsum(sung), []
    for i in range(SPOTS):
        mid = int(np.searchsorted(count, (i + 0.5) / SPOTS * count[-1]))
        a = int(np.clip(mid - n // 2, 0, max(0, len(sung) - n)))
        if not out or a - out[-1] >= n * 3 // 4:
            out.append(a)
    return [a * step for a in out]


def _sung(level: np.ndarray) -> np.ndarray:
    return level > max(-50.0, float(np.percentile(level, 95)) - 20)


def _pitch(x: np.ndarray) -> np.ndarray:
    """MIDI number per hop by autocorrelation, 0 where there is no clear one."""
    hop, w, lo, hi = SR * HOP_MS // 1000, 4096, SR // 900, SR // 75
    x, win = np.pad(x.mean(axis=0), (0, w)), np.hanning(w).astype(np.float32)
    bias = np.fft.irfft(np.abs(np.fft.rfft(win, 2 * w)) ** 2)[lo:hi]
    bias /= float((win**2).sum())
    out = []
    for i in range(0, len(x) - w + 1, hop * 256):
        f = np.lib.stride_tricks.sliding_window_view(x[i : i + hop * 255 + w], w)[::hop] * win
        a = np.fft.irfft(np.abs(np.fft.rfft(f, 2 * w)) ** 2)[:, :hi]
        k = a[:, lo:hi] / (a[:, :1] + 1e-9) / bias
        top = k.max(axis=1)
        near = np.argmax(k > 0.9 * top[:, None], axis=1)  # the first of several periods
        lag = lo + np.array([n + int(np.argmax(r[n : n + 40])) for n, r in zip(near, k)])
        out.append(np.where(top > 0.6, 69 + 12 * np.log2(SR / lag / 440), 0))
    return np.concatenate(out)


def evidence(mix: np.ndarray, man: np.ndarray, woman: np.ndarray) -> np.ndarray:
    """Of the sung time: only the man, only the woman, both equally, both with notes of their own."""
    x, m, w = (_level(v) for v in (mix, man, woman))
    sung = _sung(x)
    a, b = (np.pad(p, (0, max(0, len(x) - len(p))))[: len(x)] for p in (_pitch(man), _pitch(woman)))
    d, apart = m - w, np.abs(a - b)
    # An octave or a twelfth is more likely an overtone.
    own = (
        (np.minimum(m, w) > x - 14)
        & (a > 0)
        & (b > 0)
        & (apart > 1.5)
        & (np.abs(apart - 12) > 0.7)
        & (np.abs(apart - 19) > 0.7)
    )
    return (
        np.array([c[sung].mean() for c in (d > ALONE_DB, d < -ALONE_DB, np.abs(d) < EQUAL_DB, own)])
        if sung.any()
        else np.zeros(4)
    )


def is_duet(man: float, woman: float, both: float, apart: float, expected: bool = False) -> bool:
    rare = min(man, woman)
    return rare >= (ALONE if expected else TURNS) or (
        rare >= ALONE and rare + both >= PRESENT and apart >= APART
    )


def _listen(net, x: np.ndarray, sung: np.ndarray, ctx: Ctx) -> np.ndarray:
    ladder = Adaptive([net.chunk, net.chunk // 2, net.chunk // 4], net.id)
    spots, heard, i = _spots(x, sung, net.chunk), [], 0
    while i < len(spots):
        c = ladder.size
        piece = x[:, spots[i] : spots[i] + c]
        try:
            y = net._run(
                np.pad(piece, ((0, 0), (0, c - piece.shape[1]))),
                ctx,
                i / len(spots),
                (i + 1) / len(spots),
            )[:, : piece.shape[1]]
        except Exception as e:
            ladder.shrink(e)
            Runtime.trim()
            continue
        heard.append((piece, y[:2], y[2:]))
        i += 1
    return evidence(*(np.concatenate(v, axis=1) for v in zip(*heard)))


def split_voices(rt: Runtime, p: dict, ctx: Ctx) -> dict:
    """params: input (all vocals), out_dir, expected? (somebody says it is a duet), model?, device?, wait_vram_s?

    `files` is null for songs that are no duet; `shares` is what `evidence` found. Both stems are 48 kHz and as long as the input."""
    model = resolve("separation.voices", p.get("model"), p.get("tier") or "max")
    x, sr = audio.read(p["input"])
    n = -(-x.shape[1] * audio.OUT_SR // sr)
    x = resample(audio.stereo(x), sr, SR)
    sung = _sung(_level(x))
    none = {"files": None, "shares": None, "model": model}
    if sung.sum() * HOP_MS < 10_000:
        return none
    ctx.progress(0.02)
    device = rt.device(model, p, ctx)
    net = rt.get(model, device, lambda d: _separator(model, d), ctx)
    found = _listen(net, x, sung, ctx.sub(0.05, 0.2))
    log.info("man %.2f, woman %.2f, both %.2f, with different notes %.2f in excerpts", *found)
    if not is_duet(*found, p.get("expected", False)):
        return none | {"shares": found.round(3).tolist()}
    y = net(x, ctx.sub(0.2, 0.95))
    found = evidence(x, y[:2], y[2:])
    log.info("man %.2f, woman %.2f, both %.2f, with different notes %.2f", *found)
    if not is_duet(*found, p.get("expected", False)):
        return none | {"shares": found.round(3).tolist()}
    out, files = Path(p["out_dir"]), {}
    out.mkdir(parents=True, exist_ok=True)
    for name, stem in zip(STEMS, (y[:2], y[2:])):
        ctx.check()
        audio.write_flac(out / f"{name}.flac", fit_length(resample(stem, SR, audio.OUT_SR), n))
        files[name] = str(out / f"{name}.flac")
    ctx.progress(1.0)
    return {"files": files, "shares": found.round(3).tolist(), "model": model}
