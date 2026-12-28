"""Finds sung phrases in a separated vocal track.

Loudness alone keeps breaths and leaked instruments; a speech/singing detector alone
drops long vowels. A frame counts as singing when it is loud enough for this song
and its surroundings look like a voice to FireRedVAD (loudness only if that model
is not installed).
"""

from __future__ import annotations

from dataclasses import dataclass

import numpy as np

from .dsp import rms_db, runs
from .manifest import installed, require
from .runtime import Runtime, apply_weights, load_checkpoint, torch

HOP = 10  # ms


@dataclass
class Activity:
    db: np.ndarray  # level per 10 ms
    on: np.ndarray  # bool per 10 ms
    voice: np.ndarray | None  # model probability per 10 ms
    kind: np.ndarray | None = None  # (n, 2): speech and singing, smoothed over 0.3 s

    def spans(self) -> list[tuple[int, int]]:
        """Sung regions in ms."""
        return [(a * HOP, b * HOP) for a, b in runs(self.on)]

    def talk(self) -> list[tuple[int, int]] | None:
        """Where somebody talks or raps instead of singing, in ms. None if the model is not installed.

        Only what is clearly not sung: a line wrongly taken for talking would lose its melody."""
        if self.kind is None:
            return None
        speech, singing = self.kind[:, 0], self.kind[:, 1]
        on = (speech >= 0.5) & (singing <= 0.35) & (speech >= singing + 0.3)
        for a, b in runs(~on):  # pauses between words, but not singing
            if b - a <= 40 and a > 0 and b < len(on) and singing[a:b].max() <= 0.35:
                on[a:b] = True
        return [(a * HOP, b * HOP) for a, b in runs(on) if b - a >= 20]


def kaldi_fbank(x: np.ndarray, cmvn_path) -> np.ndarray:
    """80-bin Kaldi features of 16 kHz float audio, normalised with a Kaldi CMVN file."""
    import kaldi_native_fbank as knf

    o = knf.FbankOptions()
    o.frame_opts.dither = 0.0
    o.frame_opts.snip_edges = True
    o.mel_opts.num_bins = 80
    f = knf.OnlineFbank(o)
    f.accept_waveform(16000, (np.clip(x, -1, 1) * 32767).astype(np.float32))
    n = f.num_frames_ready
    if n == 0:
        return np.zeros((0, 80), np.float32)
    feats = np.stack([f.get_frame(i) for i in range(n)])
    mean, istd = _cmvn(str(cmvn_path))
    return ((feats - mean) * istd).astype(np.float32)


_cmvn_cache: dict[str, tuple[np.ndarray, np.ndarray]] = {}


def _cmvn(path: str) -> tuple[np.ndarray, np.ndarray]:
    """Reads a binary Kaldi matrix (`\\0BDM ` or `\\0BFM `) of accumulated statistics."""
    if path not in _cmvn_cache:
        raw = open(path, "rb").read()
        at = raw.index(b"\0B") + 2
        kind = raw[at : at + 3]
        dtype = {b"DM ": np.float64, b"FM ": np.float32}[kind]
        rows = int.from_bytes(raw[at + 4 : at + 8], "little")
        cols = int.from_bytes(raw[at + 9 : at + 13], "little")
        s = np.frombuffer(raw, dtype, rows * cols, at + 13).reshape(rows, cols).astype(np.float64)
        mean = s[0, :-1] / s[0, -1]
        var = np.maximum(s[1, :-1] / s[0, -1] - mean**2, 1e-20)
        _cmvn_cache[path] = (mean, 1 / np.sqrt(var))
    return _cmvn_cache[path]


def _load_vad():
    from .nets.firered import FireRedVad

    ck = load_checkpoint(require("firered-vad") / "AED/model.pth.tar")
    net = FireRedVad(ck["args"])
    apply_weights(net, ck["model_state_dict"])
    return net.eval()


def voice_probability(rt: Runtime, x: np.ndarray) -> np.ndarray | None:
    """(n, 2): speech and singing. The third class of the model is music."""
    if not installed("firered-vad"):
        return None
    net, t = rt.helper("firered-vad", _load_vad), torch()
    feats = kaldi_fbank(x, require("firered-vad") / "AED/cmvn.ark")
    if len(feats) == 0:
        return None
    with t.inference_mode():
        p = [
            net(t.from_numpy(feats[i : i + 30000])[None])[0].numpy()
            for i in range(0, len(feats), 30000)
        ]
    return np.concatenate(p)[:, :2]


def activity(rt: Runtime | None, x: np.ndarray, sr: int = 16000) -> Activity:
    """x: 16 kHz mono separated vocals."""
    db = rms_db(x, sr, HOP, 40)
    ref = float(np.percentile(db, 95))
    if ref < -65:  # nothing but separation residue
        return Activity(db, np.zeros(len(db), bool), None)
    floor = float(np.percentile(db, 10))
    low = max(ref - 38, min(floor + 8, ref - 22), -62)
    high = low + 8
    on = db > low
    for a, b in runs(on):  # hysteresis: a region must reach the upper threshold
        if db[a:b].max() < high:
            on[a:b] = False
    voice, kind = voice_probability(rt, x) if rt else None, None
    if voice is not None:
        both = np.pad(voice, ((0, max(0, len(db) - len(voice))), (0, 0)), mode="edge")[: len(db)]
        kind = np.stack(
            [np.convolve(both[:, i], np.ones(31) / 31, "same") for i in range(2)], axis=1
        )
        voice = both.max(axis=1)
        smooth = np.convolve(voice, np.ones(31) / 31, "same")
        for a, b in runs(on):
            if smooth[a:b].max() < 0.35:
                on[a:b] = False
    for a, b in runs(~on):  # close consonant gaps
        if b - a < 12 and a > 0 and b < len(on):
            on[a:b] = True
    for a, b in runs(on):
        if b - a < 10:
            on[a:b] = False
    return Activity(db, on, voice, kind)


def phrases(
    act: Activity, max_ms: int = 28000, join_ms: int = 700, min_ms: int = 2500, pad_ms: int = 200
) -> list[tuple[int, int]]:
    """Chunks for recognition: cut at pauses, no longer than max_ms, short ones merged."""
    parts = [list(s) for s in act.spans()]
    if not parts:
        return []
    out = [parts[0]]
    for s in parts[1:]:
        gap, joined = s[0] - out[-1][1], s[1] - out[-1][0]
        if joined <= max_ms and (
            gap < join_ms or (gap < 2500 and min(s[1] - s[0], out[-1][1] - out[-1][0]) < min_ms)
        ):
            out[-1][1] = s[1]
        else:
            out.append(s)
    cut: list[tuple[int, int]] = []
    todo = [tuple(s) for s in reversed(out)]
    while todo:
        a, b = todo.pop()
        if b - a <= max_ms:
            cut.append((a, b))
            continue
        # Quietest 100 ms, avoiding the edges.
        i, j = (a + min(4000, (b - a) // 4)) // HOP, min((a + max_ms) // HOP, (b - 1500) // HOP)
        level = np.convolve(act.db[i:j], np.ones(10) / 10, "same")
        mid = (i + int(np.argmin(level))) * HOP
        todo += [(mid, b), (a, mid)]
    end = len(act.db) * HOP
    padded = []
    for k, (a, b) in enumerate(cut):
        lo = 0 if k == 0 else (cut[k - 1][1] + a) // 2
        hi = end if k + 1 == len(cut) else (b + cut[k + 1][0]) // 2
        padded.append((max(a - pad_ms, lo, 0), min(b + pad_ms, hi, end)))
    return [(a, b) for a, b in padded if b > a]
