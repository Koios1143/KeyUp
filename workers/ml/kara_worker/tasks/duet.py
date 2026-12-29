"""Duets of two singers of the same sex: one stem for each voice.

The model separates any two people, but it numbers them anew in every chunk and never says who they are.
Neighbouring chunks overlap by three quarters, and each is turned around to fit what is already there. That
holds as long as both are heard within one chunk. After a longer solo the voice that comes in may land in
either stem; such places are returned as `breaks`, unless the two voices are clearly different.
"""

from __future__ import annotations

import logging
from pathlib import Path

import numpy as np

from .. import audio
from ..context import Ctx
from ..dsp import fit_length, resample
from ..manifest import resolve
from ..runtime import Adaptive, Runtime
from .separate import SR, on_separator
from .voices import HOP_MS, _level, _pitch, _spots, _sung

log = logging.getLogger("kara.duet")
FPS = 1000 // HOP_MS

# Share of the sung time of an excerpt of the lead (without harmonies) with two different notes. Two
# women: 0.23, 0.12, 0.08 in the best three of twelve excerpts; a man and a woman 0.69, 0.61, 0.59.
# Of eleven other songs one had 0.34 and then 0.05, one 0.15 and 0.05, the rest at most 0.07. With
# all vocals instead of the lead, harmonies look the same as a second singer.
PAIR, PAIR_TWICE = 0.18, 0.10
# Where two lines of the lyrics are sung at the same time, a single excerpt is enough.
PAIR_TOLD = 0.08

SILENT_S = 6.0  # a voice that pauses for longer is not heard twice within one chunk
FIT = 0.25  # the other order must be worse by this part of the energy
# Of blocks of 8 s of two women, 54 % were nearer to the right voice, 2 % clearly so; of a man and a
# woman all, 71 % clearly.
ALIKE = 0.4


def together(mix: np.ndarray, one: np.ndarray, two: np.ndarray) -> float:
    """Share of the sung time in which both sing notes of their own."""
    x, a, b = (_level(v) for v in (mix, one, two))
    p, q = (_pitch(v)[: len(x)] for v in (one, two))
    apart, sung = np.abs(p - q), _sung(x)
    # An octave or a twelfth is more likely an overtone.
    own = (
        (np.minimum(a, b) > x - 10)
        & (p > 0)
        & (q > 0)
        & (apart > 1.5)
        & (np.abs(apart[:, None] - np.array([12, 19, 24])) > 0.7).all(axis=1)
    )
    return float((own & sung).sum() / max(sung.sum(), 3 * FPS))


def is_pair(shares: list[float], told: bool = False) -> bool:
    best = sorted(shares, reverse=True) + [0.0, 0.0]
    return (best[0] >= PAIR and best[1] >= PAIR_TWICE) or (told and best[0] >= PAIR_TOLD)


def _listen(net, x: np.ndarray, spots: list[int], ctx: Ctx) -> list[float]:
    ladder, out = Adaptive([net.chunk, net.chunk // 2], net.id), []
    while len(out) < len(spots):
        c, i = ladder.size, len(out)
        piece = x[:, spots[i] : spots[i] + c]
        piece = np.pad(piece, ((0, 0), (0, c - piece.shape[1])))
        try:
            y = net._run(piece, ctx, i / len(spots), (i + 1) / len(spots))
        except Exception as e:
            ladder.shrink(e)
            Runtime.trim()
            continue
        out.append(together(piece, y[:2], y[2:]))
    return out


def _turned(old: np.ndarray, new: np.ndarray) -> tuple[bool, float]:
    """Whether `new` fits better with its voices exchanged, and by how much of its energy."""
    same, swap = (float(((old - v) ** 2).sum()) for v in (new, new[[2, 3, 0, 1]]))
    return swap < same, abs(same - swap) / (float((new**2).sum()) + 1e-9)


def split(net, x: np.ndarray, ctx: Ctx) -> tuple[np.ndarray, list[int]]:
    """x: (2, n) -> two stereo voices (4, n), and the samples at which a chunk fitted either way."""
    n = x.shape[1]
    ladder = Adaptive([net.chunk, net.chunk * 3 // 4, net.chunk // 2], net.id)
    out, weight, loose = np.zeros((4, n), np.float32), np.zeros(n, np.float32), []
    pos = -(ladder.size // 2)
    while pos < n:
        c = ladder.size
        a, b = max(pos, 0), min(pos + c, n)
        piece = x[:, a:b]
        if np.abs(piece).max() > 1e-5:
            piece = np.pad(
                piece, ((0, 0), (a - pos, pos + c - b)), mode="reflect" if b - a > 1 else "edge"
            )
            try:
                y = net._run(piece, ctx, a / n, b / n)[:, a - pos : b - pos]
            except Exception as e:
                ladder.shrink(e)
                Runtime.trim()
                pos = max(pos, -(ladder.size // 2))
                continue
            win = (np.sin(np.pi * (np.arange(c, dtype=np.float32) + 0.5) / c) ** 2 + 1e-6)[
                a - pos : b - pos
            ]
            known = weight[a:b] > 1e-3
            if known.any():
                turned, sure = _turned(out[:, a:b][:, known] / weight[a:b][known], y[:, known])
                if sure < FIT and np.abs(y[:, known]).max() > 1e-3:
                    loose.append((a + b) // 2)
                if turned:
                    y = y[[2, 3, 0, 1]]
            out[:, a:b] += y * win
            weight[a:b] += win
        pos += c // 4
    ctx.progress(1.0)
    return out / np.maximum(weight, 1e-3), loose


def _timbre(v: np.ndarray, frames: np.ndarray) -> np.ndarray:
    """Cepstrum of the mel spectrum per frame, without the level."""
    w = 4096
    f = np.fft.rfftfreq(w, 1 / SR)
    edges = 700 * (10 ** (np.linspace(230, 2950, 34) / 2595) - 1)[:, None]
    bank = np.clip(
        np.minimum(
            (f - edges[:-2]) / (edges[1:-1] - edges[:-2]),
            (edges[2:] - f) / (edges[2:] - edges[1:-1]),
        ),
        0,
        None,
    ).astype(np.float32)
    dct = np.cos(np.pi * np.outer(np.arange(1, 14), (np.arange(32) + 0.5) / 32))
    x, win = np.pad(v.mean(axis=0), (w // 2, w)), np.hanning(w).astype(np.float32)
    at = np.flatnonzero(frames)
    at = at[:: max(1, len(at) // 600)]  # half a minute says enough
    s = np.stack([np.abs(np.fft.rfft(x[i * SR // FPS :][:w] * win)) ** 2 for i in at])
    return np.log(s @ bank.T + 1e-6) @ dct.T


def _nearer(before: list[np.ndarray], after: list[np.ndarray]) -> float:
    """1: the voices follow in this order, -1: exchanged, near 0: no telling."""
    sd = np.concatenate(before + after).std(axis=0) + 1e-6
    a, b = ([v.mean(axis=0) / sd for v in side] for side in (before, after))
    same, swap = (
        sum(float(((a[i] - b[j]) ** 2).sum()) for i, j in pairs)
        for pairs in (((0, 0), (1, 1)), ((0, 1), (1, 0)))
    )
    return (swap - same) / (swap + same + 1e-9)


def follow(y: np.ndarray, loose: list[int]) -> list[int]:
    """Exchanges the voices in place from where they are clearly the other way around, and returns the samples from which nobody can tell."""
    level = [_level(y[:2]), _level(y[2:])]
    top = max(float(np.percentile(v, 95)) for v in level)
    on = np.array([v > max(-50.0, top - 20) for v in level])
    cuts = {i * FPS // SR for i in loose}
    for v in on:
        at = np.flatnonzero(v)
        cuts |= {int(b) for a, b in zip(at, at[1:]) if b - a > SILENT_S * FPS}
    hop, breaks, start = SR // FPS, [], 0
    for cut, end in zip(sorted(cuts), [*sorted(cuts)[1:], on.shape[1]]):
        parts = [(start, cut), (cut, end)]
        if all(on[k, a:b].sum() >= 2 * FPS for a, b in parts for k in (0, 1)):
            before, after = (
                [_timbre(y[2 * k : 2 * k + 2, a * hop : b * hop], on[k, a:b]) for k in (0, 1)]
                for a, b in parts
            )
            near = _nearer(before, after)
            if near <= -ALIKE:
                y[:, cut * hop :] = y[[2, 3, 0, 1], cut * hop :]
                on[:, cut:] = on[::-1, cut:].copy()
            if abs(near) >= ALIKE:
                continue
        breaks.append(cut * hop)
        start = cut
    return breaks


def split_duet(rt: Runtime, p: dict, ctx: Ctx) -> dict:
    """params: input (all vocals), lead (without harmonies; it decides), out_dir, spots? (ms at which two lines are sung at once), expected? (somebody says it is a duet), model?, device?, wait_vram_s?

    `files` is null when no second singer is heard. Else voices 1 and 2, 48 kHz and as long as the input; from each of `breaks` (ms) on
    they may have changed places."""
    model = resolve("separation.duet", p.get("model"), p.get("tier") or "max")
    x, sr = audio.read(p["lead"])
    x = resample(audio.stereo(x), sr, SR)
    sung = _sung(_level(x))
    none = {"files": None, "shares": [], "breaks": [], "model": model}
    if sung.sum() < 10 * FPS:
        return none
    ctx.progress(0.02)
    use = lambda work: on_separator(rt, model, p, ctx, work)[0]

    def ask(net) -> list[float]:
        told = [
            int(np.clip(t * SR // 1000 - net.chunk // 2, 0, max(0, x.shape[1] - net.chunk)))
            for t in (p.get("spots") or [])[:8]
        ]
        return _listen(net, x, told, ctx.sub(0.03, 0.1)) if told else []

    shares = use(ask)
    if not is_pair(shares, True):
        shares += use(lambda net: _listen(net, x, _spots(x, sung, net.chunk), ctx.sub(0.1, 0.2)))
        if not is_pair(shares, bool(p.get("expected"))):
            log.info("no second singer, different notes at most %.2f of an excerpt", max(shares))
            return none | {"shares": np.round(shares, 3).tolist()}
    x, sr = audio.read(p["input"])
    n = -(-x.shape[1] * audio.OUT_SR // sr)
    x = resample(audio.stereo(x), sr, SR)
    y, loose = use(lambda net: split(net, x, ctx.sub(0.2, 0.9)))
    breaks = follow(y, loose)
    log.info("two singers; %d places where they may have changed", len(breaks))
    out, files = Path(p["out_dir"]), {}
    out.mkdir(parents=True, exist_ok=True)
    for name, stem in (("1", y[:2]), ("2", y[2:])):
        ctx.check()
        audio.write_flac(
            out / f"voice-{name}.flac", fit_length(resample(stem, SR, audio.OUT_SR), n)
        )
        files[name] = str(out / f"voice-{name}.flac")
    ctx.progress(1.0)
    return {
        "files": files,
        "shares": np.round(shares, 3).tolist(),
        "breaks": [b * 1000 // SR for b in breaks],
        "model": model,
    }
