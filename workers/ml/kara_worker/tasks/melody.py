"""Pitch curve, notes, loudness and beats."""

from __future__ import annotations

import json
import logging

import numpy as np

from .. import audio
from ..context import Ctx
from ..dsp import mel_filterbank, resample, runs
from ..errors import GpuOutOfMemory, InvalidInput, ModelFailed, is_oom
from ..manifest import installed, require, resolve
from ..runtime import (
    Adaptive,
    Runtime,
    apply_weights,
    finite,
    load_checkpoint,
    on_device,
    torch,
)
from ..vad import activity, phrases

log = logging.getLogger("kara.melody")
HOP_MS = 10


class F0:
    def __init__(self, model_id: str, device: str):
        from ..nets.rmvpe import Rmvpe

        self.device, net = device, Rmvpe()
        state = load_checkpoint(require(model_id) / "rmvpe.pt")
        apply_weights(net, state)
        self.net = net.eval().to(device)
        self.cents = 20 * np.arange(360) + 1997.3794084376191  # above 10 Hz

    def __call__(self, x: np.ndarray, ctx: Ctx, threshold: float = 0.04) -> np.ndarray:
        """16 kHz audio -> MIDI note number per 10 ms, 0 where nothing is sung."""
        t = torch()
        with t.inference_mode():
            wav = np.pad(x, (0, max(0, 1024 - len(x))))
            mel = self.net.mel(t.from_numpy(wav.astype(np.float32)).to(self.device))
            n, out, pos, side = mel.shape[1], [], 0, 64
            ladder = Adaptive([3008, 1504, 512], "f0")
            while pos < n:
                a, b = max(0, pos - side), min(n, pos + ladder.size + side)
                m = mel[:, a:b]
                m = t.nn.functional.pad(m, (0, -m.shape[1] % 32), value=float(np.log(1e-5)))
                try:
                    y = self.net(m[None])[0].float().cpu().numpy()
                    finite(y, self.device, "f0")
                except Exception as e:
                    ladder.shrink(e)
                    Runtime.trim()
                    continue
                end = min(n, pos + ladder.size)
                out.append(y[pos - a : end - a])
                pos = end
                ctx.progress(pos / n)
        s = np.concatenate(out)
        peak = s.argmax(1)
        near = np.clip(peak[:, None] + np.arange(-4, 5), 0, 359)
        w = np.take_along_axis(s, near, 1)
        w = np.where(np.abs(peak[:, None] + np.arange(-4, 5) - near) > 0, 0, w)
        hz = 10 * 2 ** ((w * self.cents[near]).sum(1) / np.maximum(w.sum(1), 1e-9) / 1200)
        midi = 69 + 12 * np.log2(hz / 440)
        return np.where(s.max(1) > threshold, midi, 0.0)


def clean_f0(midi: np.ndarray, on: np.ndarray) -> np.ndarray:
    """Drops specks, unsung regions and lone octave jumps; fills gaps of up to 30 ms."""
    m = np.where(on[: len(midi)], midi, 0.0)
    for a, b in runs(m == 0):
        if 0 < a and b < len(m) and b - a <= 3 and abs(m[a - 1] - m[b]) < 1.5:
            m[a:b] = np.linspace(m[a - 1], m[b], b - a + 2)[1:-1]
    for a, b in runs(m > 0):
        seg = m[a:b]
        if b - a < 4:
            m[a:b] = 0
            continue
        for i, j in runs(np.abs(np.diff(seg, prepend=seg[0])) > 7):
            stop = next(
                (k for k in range(j, min(j + 8, len(seg))) if abs(seg[k] - seg[max(i - 1, 0)]) < 2),
                None,
            )
            if stop and i > 0:
                seg[i:stop] = np.linspace(seg[i - 1], seg[stop], stop - i + 2)[1:-1]
    return m


class Game:
    """GAME note transcription with ONNX Runtime. Its sampling is random: repeated runs differ
    in a few short notes, on the CPU as much as on the GPU."""

    STEPS = 8
    LIMIT_MB = 3072

    def __init__(self, model_id: str, device: str):
        torch()  # brings the CUDA libraries that ONNX Runtime needs
        import onnxruntime as ort

        d = require(model_id)
        self.cfg = json.loads((d / "config.json").read_text("utf-8"))
        o = ort.SessionOptions()
        o.log_severity_level = 3
        o.intra_op_num_threads = _threads()
        cuda = (
            "CUDAExecutionProvider",
            {
                "arena_extend_strategy": "kSameAsRequested",
                "gpu_mem_limit": self.LIMIT_MB << 20,
                "cudnn_conv_algo_search": "HEURISTIC",
            },
        )
        on = lambda n: (
            [cuda, "CPUExecutionProvider"]
            if device == "cuda" and "bd" not in n
            else ["CPUExecutionProvider"]
        )
        self.s = {
            n: ort.InferenceSession(str(d / f"{n}.onnx"), o, providers=on(n))
            for n in ("encoder", "segmenter", "estimator", "dur2bd", "bd2dur")
        }
        self.device = device
        if device == "cuda" and self.s["segmenter"].get_providers()[0] != cuda[0]:
            log.warning("ONNX Runtime cannot use the GPU; notes run on the CPU")

    def __call__(
        self, x: np.ndarray, ctx: Ctx, lang: str | None = None
    ) -> list[tuple[float, float, float]]:
        """44.1 kHz mono -> (start s, end s, midi)."""
        b = lambda v, t: np.array([v], t)
        run = lambda n, **k: self.s[n].run(None, k)
        dur = len(x) / self.cfg["samplerate"]
        seg, est, mask = run(
            "encoder", waveform=x[None].astype(np.float32), duration=b(dur, np.float32)
        )
        known = run("dur2bd", durations=np.array([[dur]], np.float32), maskT=mask)[0]
        bd, code = known, (self.cfg.get("languages") or {}).get(lang or "", 0)
        for i in range(self.STEPS if self.cfg.get("loop") else 1):
            ctx.check()
            bd = run(
                "segmenter",
                x_seg=seg,
                language=b(code, np.int64),
                known_boundaries=known,
                prev_boundaries=bd,
                t=b(i / self.STEPS, np.float32),
                maskT=mask,
                threshold=np.array(0.2, np.float32),
                radius=np.array(2, np.int64),
            )[0]
        d, mask_n = run("bd2dur", boundaries=bd, maskT=mask)
        ok, pitch = run(
            "estimator",
            x_est=est,
            boundaries=bd,
            maskT=mask,
            maskN=mask_n,
            threshold=np.array(0.2, np.float32),
        )
        end = np.cumsum(d[0])
        return [
            (float(e - l), float(e), float(m))
            for l, e, m, p, k in zip(d[0], end, pitch[0], ok[0], mask_n[0])
            if p and k and l > 0
        ]


def _threads() -> int:
    import os

    return max(1, min(8, (os.cpu_count() or 4) // 2))


def notes_from_f0(midi: np.ndarray, min_ms: int = 80) -> list[tuple[float, float, float]]:
    """Fallback without a note model: a semitone hidden Markov model over the pitch curve."""
    out = []
    for a, b in runs(midi > 0):
        seg = midi[a:b]
        lo, hi = int(np.floor(seg.min())) - 1, int(np.ceil(seg.max())) + 1
        tune = _tuning(seg)
        states = np.arange(lo, hi + 1) + tune
        cost = np.minimum(np.abs(seg[:, None] - states[None]), 2.0) ** 2 / (2 * 0.35**2)
        jump = 9.0 + 0.25 * np.abs(states[:, None] - states[None])  # price of changing note
        np.fill_diagonal(jump, 0)
        total, back = cost[0], np.zeros(cost.shape, np.int32)
        for i in range(1, len(seg)):
            step = total[:, None] + jump
            back[i] = step.argmin(0)
            total = step.min(0) + cost[i]
        s = int(total.argmin())
        path = np.empty(len(seg), int)
        for i in range(len(seg) - 1, -1, -1):
            path[i] = s
            s = back[i, s]
        for i, j in _constant(path):
            if (j - i) * HOP_MS >= min_ms:
                out.append(
                    ((a + i) * HOP_MS / 1000, (a + j) * HOP_MS / 1000, float(np.median(seg[i:j])))
                )
    return out


def _tuning(m: np.ndarray) -> float:
    z = np.exp(2j * np.pi * m).mean()
    return float(np.angle(z) / (2 * np.pi)) if abs(z) > 0.2 else 0.0


def _constant(p: np.ndarray) -> list[tuple[int, int]]:
    at = np.flatnonzero(np.diff(p)) + 1
    return list(zip([0, *at.tolist()], [*at.tolist(), len(p)]))


class Beats:
    def __init__(self, model_id: str, device: str):
        from ..nets.beat_this import BeatThis

        ck = load_checkpoint(next(require(model_id).glob("*.ckpt")))
        hp = ck.get("hyper_parameters", {})
        keys = ("spect_dim", "transformer_dim", "ff_mult", "n_layers", "head_dim", "stem_dim")
        net = BeatThis(**{k: hp[k] for k in keys if k in hp})
        apply_weights(net, {k.removeprefix("model."): v for k, v in ck["state_dict"].items()})
        self.device, self.net = device, net.eval().to(device)
        self.bank = mel_filterbank(22050, 1024, 128, 30, 11000, htk=False, norm=False)

    def __call__(self, x: np.ndarray, ctx: Ctx) -> tuple[np.ndarray, np.ndarray]:
        """22.05 kHz mono -> beat and downbeat times in seconds."""
        t = torch()
        with t.inference_mode():
            w = t.hann_window(1024)
            mag = (
                t.stft(
                    t.from_numpy(x.astype(np.float32))[None],
                    1024,
                    441,
                    window=w,
                    center=True,
                    pad_mode="reflect",
                    return_complex=True,
                ).abs()[0]
                / 1024**0.5
            )
            spec = t.log1p(1000 * (t.from_numpy(self.bank).float() @ mag)).T
            n, size, edge = len(spec), 1500, 6
            beat, down = t.full((n,), -1000.0), t.full((n,), -1000.0)
            starts = list(range(-edge, max(1, n - edge), size - 2 * edge))
            if n > size - 2 * edge:
                starts[-1] = n - (size - edge)
            for k, a in enumerate(reversed(starts)):  # earlier chunks win where they overlap
                lo, hi = max(a, 0), min(a + size, n)
                piece = t.nn.functional.pad(
                    spec[lo:hi], (0, 0, lo - a, max(0, min(edge, a + size - n)))
                )
                b, d = self.net(piece[None].to(self.device))
                b, d = b[0].float().cpu(), d[0].float().cpu()
                finite((b + d).numpy(), self.device, "beats")
                i, j = a + edge, min(a + len(piece) - edge, n)
                beat[max(i, 0) : j], down[max(i, 0) : j] = (
                    b[max(i, 0) - a : j - a],
                    d[max(i, 0) - a : j - a],
                )
                ctx.progress((k + 1) / len(starts))
        return _peaks(beat.numpy()), _peaks(down.numpy())


def _peaks(y: np.ndarray) -> np.ndarray:
    pad = np.pad(y, 3, constant_values=-1e9)
    top = np.lib.stride_tricks.sliding_window_view(pad, 7).max(1)
    at = np.flatnonzero((y == top) & (y > 0))
    keep = [g.mean() for g in np.split(at, np.flatnonzero(np.diff(at) > 1) + 1) if len(g)]
    return np.array(keep) / 50


def tempo(beats: np.ndarray) -> float | None:
    if len(beats) < 4:
        return None
    d = np.diff(beats)
    mid = np.median(d)
    good = d[np.abs(d - mid) < 0.12 * mid]
    return round(60 / float(good.mean()), 2)


UNSURE = 0.25  # confidence of a note whose pitch nothing confirms; users of the chart ignore notes below 0.3


def second_opinion(x: np.ndarray, n: int, lo: float = 75, hi: float = 1100) -> np.ndarray:
    """MIDI per 10 ms from the normalised autocorrelation of 16 kHz audio, 0 where it shows no period.
    Independent of the models. Harmonies can move it by whole octaves, so compare modulo 12."""
    sr, w, lags = 16000, 1024, int(16000 / lo) + 2
    hop = sr * HOP_MS // 1000
    x = np.pad(x, (w // 2, max(w, n * hop + w - len(x))))
    out, lag = np.zeros(n), np.arange(lags)
    for i in range(0, n, 512):
        at = np.arange(i, min(n, i + 512))
        f = x[at[:, None] * hop + np.arange(w)].astype(np.float64)
        r = np.fft.irfft(np.abs(np.fft.rfft(f, 2 * w)) ** 2)[:, :lags]
        c = np.pad(np.cumsum(f**2, 1), ((0, 0), (1, 0)))
        d = 2 * r / np.maximum(c[:, w - lag] + c[:, -1:] - c[:, lag], 1e-9)
        top = (d[:, 1:-1] > d[:, :-2]) & (d[:, 1:-1] >= d[:, 2:]) & (lag[1:-1] >= sr / hi)
        v = np.where(top, d[:, 1:-1], -1.0)
        best = v.max(1)
        k, q = (v >= 0.9 * best[:, None]).argmax(1) + 1, np.arange(len(at))
        a, b, e = d[q, k - 1], d[q, k], d[q, k + 1]
        bend = np.minimum(a - 2 * b + e, -1e-9)
        out[at] = np.where(
            best > 0.5,
            69 + 12 * np.log2(sr / (k + np.clip(0.5 * (a - e) / bend, -0.5, 0.5)) / 440),
            0,
        )
    return out


def _plateaus(v: np.ndarray, sure: np.ndarray, size: int, width: float = 1.0) -> list[float]:
    """Pitches held for at least `size` frames (NaN ends a stretch), half of them `sure`."""
    out, i = [], 0
    while i + size <= len(v):
        j, lo, hi = i, np.inf, -np.inf
        while j < len(v) and max(hi, v[j]) - min(lo, v[j]) <= width:  # false for NaN
            lo, hi, j = min(lo, v[j]), max(hi, v[j]), j + 1
        if j - i >= size and sure[i:j].mean() >= 0.5:
            out.append(float(np.median(v[i:j])))
            i = j
        else:
            i += 1
    return out


def refine(
    found: list[tuple[float, float, float]], midi: np.ndarray, other: np.ndarray
) -> list[tuple[float, float, float]]:
    """Fits notes to what is sung. The note model gives one pitch to passages that move, and sets
    borders early or late. Where a second estimate confirms the pitch curve and the curve stays at
    another pitch, the note is split there or corrected. Slides and ornaments leave it as it is."""
    HELD, SHORT, CHANGE = 8, 6, 4.0  # frames, frames, price of a change of pitch
    other = other[: len(midi)]
    same = np.abs((midi - other + 6) % 12 - 6) < 0.7
    sure = (midi > 0) & (other > 0) & same
    line = np.where(
        (midi > 0) & (same | (other == 0)), midi, np.nan
    )  # without frames that are contradicted
    out: list[tuple[float, float, float]] = []
    for start, end, pitch in found:
        a, b = round(start * 100), min(round(end * 100), len(midi))
        v = line[a:b]
        held = [
            p
            for p in _plateaus(v, sure[a:b], HELD)
            if abs(p - pitch) > 1.2 and abs(abs(p - pitch) - 12) > 0.8
        ]
        if not held:
            out.append((start, end, pitch))
            continue
        levels = np.array([pitch, *held])
        cost = np.nan_to_num(np.minimum(np.abs(v[:, None] - levels), 1.5) ** 2)
        total, back = cost[0].copy(), np.zeros(cost.shape, int)
        for i in range(1, len(v)):
            stay = total.argmin()
            back[i] = np.where(total <= total[stay] + CHANGE, np.arange(len(levels)), stay)
            total = np.minimum(total, total[stay] + CHANGE) + cost[i]
        path = np.empty(len(v), int)
        path[-1] = total.argmin()
        for i in range(len(v) - 1, 0, -1):
            path[i - 1] = back[i, path[i]]
        cuts = [list(c) for c in _constant(path)]
        while (
            len(cuts) > 1 and min(j - i for i, j in cuts) < SHORT
        ):  # too short for a note: joins the longer neighbour
            k = min(range(len(cuts)), key=lambda k: cuts[k][1] - cuts[k][0])
            near = max(
                (q for q in (k - 1, k + 1) if 0 <= q < len(cuts)),
                key=lambda q: cuts[q][1] - cuts[q][0],
            )
            i, j = cuts[k]
            path[i:j] = path[cuts[near][0]]
            cuts = [list(c) for c in _constant(path)]
        parts = []
        for i, j in cuts:
            level = levels[path[i]]
            if path[i]:  # a pitch from the curve: the middle of what is sung there
                w = v[i:j][np.abs(v[i:j] - level) < 1]
                level = float(np.median(w)) if len(w) else float(level)
            parts.append(
                (
                    start if i == 0 else (a + i) / 100,
                    end if j == len(v) else (a + j) / 100,
                    float(level),
                )
            )
        # The border to the note before came too early: the first part belongs to that note.
        if (
            len(parts) > 1
            and out
            and parts[0][0] - out[-1][1] < 0.02
            and abs(parts[0][2] - out[-1][2]) < 0.6
        ):
            out[-1] = (out[-1][0], parts[0][1], out[-1][2])
            parts = parts[1:]
        out += parts
    # The same for the last part and the note after it.
    k = 0
    while k + 1 < len(out):
        (s0, e0, p0), (s1, e1, p1) = out[k], out[k + 1]
        cut_here = not any(abs(s1 - s) < 1e-9 for s, _, _ in found) or not any(
            abs(s0 - s) < 1e-9 for s, _, _ in found
        )
        if cut_here and s1 - e0 < 0.02 and abs(p0 - p1) < 0.6:
            out[k : k + 2] = [(s0, e1, p0 if e0 - s0 > e1 - s1 else p1)]
        else:
            k += 1
    return out


def _confidence(
    midi: np.ndarray, note: tuple[float, float, float], strong: bool
) -> tuple[float, float]:
    """Agreement of a note with the pitch curve, and its pitch moved to the curve's octave.
    `UNSURE` when the curve is elsewhere for most of the note, or missing."""
    a, b = int(note[0] * 100), max(int(note[1] * 100), int(note[0] * 100) + 1)
    v = midi[a:b]
    v = v[v > 0]
    pitch = note[2]
    if len(v) < 3:
        return UNSURE if strong else 0.2, pitch
    mid = float(np.median(v))
    if strong and abs(abs(mid - pitch) - 12) < 0.8:
        pitch += round((mid - pitch) / 12) * 12
    share = (np.abs(v - pitch) < 1.0).mean()
    if share < 1 / 3 or abs(mid - pitch) > 1.5:
        return UNSURE, pitch
    return float(np.clip(0.35 + 0.65 * share * min(1.0, len(v) / max(1, b - a) * 1.5), 0, 1)), pitch


PAD = 20  # frames of context on both sides


def overlooked(found: list[tuple[float, float, float]], midi: np.ndarray) -> list[tuple[int, int]]:
    """Frames where a voice has a clear pitch for most of a second or more, but no note."""
    bare = midi > 0
    for s, e, _ in found:
        bare[int(s * 1000 / HOP_MS) : int(np.ceil(e * 1000 / HOP_MS))] = False
    spans: list[list[int]] = []
    for a, b in runs(bare):
        if b - a < 8:  # the edges of notes
            continue
        if (
            spans
            and a - spans[-1][1] <= 40
            and not any(
                s * 1000 / HOP_MS < a and e * 1000 / HOP_MS > spans[-1][1] for s, e, _ in found
            )
        ):
            spans[-1][1] = b
        else:
            spans.append([a, b])
    return [(a, b) for a, b in spans if bare[a:b].sum() >= 60]


def melody(rt: Runtime, p: dict, ctx: Ctx) -> dict:
    """params: input (vocals or lead), f0_model?, note_model? ("none" = from f0), beat_model? ("none" = skip), mix?, bpm?, lang?, device?, wait_vram_s?"""
    src, sr = audio.read(p["input"])
    mono = src.mean(axis=0)
    del src
    x16 = resample(mono, sr, 16000)
    act = activity(rt, x16)
    f0_id = resolve("f0", p.get("f0_model"), p.get("tier"))
    if f0_id != "rmvpe":
        raise InvalidInput(f"{f0_id} is not a pitch model")
    ctx.progress(0.03)
    raw, _ = on_device(
        rt,
        f0_id,
        p,
        ctx,
        lambda d: F0(f0_id, d),
        lambda net: net(x16, ctx.sub(0.05, 0.3)),
        lambda y: "no pitch in a voice" if act.on.sum() > 300 and not (y > 0).any() else None,
    )
    n = min(len(raw), len(act.on))
    grown = np.convolve(act.on[:n], np.ones(11), "same") > 0
    midi = clean_f0(raw[:n], grown)

    note_id = p.get("note_model")
    if note_id != "none":
        try:
            note_id = resolve("notes", note_id, p.get("tier"))
        except Exception:
            if note_id:
                raise
            note_id = "none"
    if note_id == "none":
        found = notes_from_f0(midi)
    else:
        if not note_id.startswith("game-"):
            raise InvalidInput(f"{note_id} is not a note model")
        on_cpu = lambda: rt.get(note_id, "cpu", lambda d: Game(note_id, d), ctx)
        try:
            game = rt.get(note_id, rt.device(note_id, p, ctx), lambda d: Game(note_id, d), ctx)
        except GpuOutOfMemory:
            if p.get("device") == "cuda":
                raise
            log.warning("no GPU memory for %s; notes run on the CPU", note_id)
            game = on_cpu()
        rate = game.cfg["samplerate"]
        x44 = resample(mono, sr, rate)
        parts, found = phrases(act, max_ms=20000), []
        sub = ctx.sub(0.3, 0.8)
        for k, (a, b) in enumerate(parts):
            off = a / 1000
            clip = x44[a * rate // 1000 : b * rate // 1000]
            try:
                got = game(clip, sub, p.get("lang"))
            except Exception as e:
                if not is_oom(e):
                    raise
                if p.get("device") == "cuda" or game.device != "cuda":
                    raise GpuOutOfMemory(f"{note_id}: out of memory") from e
                log.warning("no GPU memory left for %s; notes run on the CPU", note_id)
                game = on_cpu()
                got = game(clip, sub, p.get("lang"))
            found += [(s + off, e + off, m) for s, e, m in got]
            sub.progress((k + 1) / len(parts))
        # Next to a much louder voice the model leaves out whole lines. On their own it hears them.
        for a, b in overlooked(found, midi):
            lo, hi = max(0, a - PAD), min(n, b + PAD)
            try:
                got = game(
                    x44[lo * HOP_MS * rate // 1000 : hi * HOP_MS * rate // 1000], sub, p.get("lang")
                )
            except Exception as e:
                if not is_oom(e):
                    raise
                break  # what was found so far is still good
            t0, t1, off = a * HOP_MS / 1000, b * HOP_MS / 1000, lo * HOP_MS / 1000
            found += [
                (max(s + off, t0), min(e + off, t1), m)
                for s, e, m in got
                if min(e + off, t1) - max(s + off, t0) >= 0.03
            ]
        found.sort()
    if note_id != "none":
        found = refine(found, midi, second_opinion(x16, n))
    notes = []
    for note in found:
        c, pitch = _confidence(midi, note, note_id != "none")
        if note[1] - note[0] >= 0.03 and 20 < pitch < 110:
            notes.append(
                {
                    "start_ms": round(note[0] * 1000),
                    "end_ms": round(note[1] * 1000),
                    "midi": round(pitch, 2),
                    "confidence": round(c, 3),
                }
            )

    beats, bpm, down = [], p.get("bpm"), []
    beat_id = p.get("beat_model")
    if beat_id != "none" and (beat_id or installed("beat-this")):
        beat_id = resolve("beats", beat_id, p.get("tier"))
        if p.get("mix"):
            m, msr = audio.read(p["mix"])
            m = m.mean(axis=0)
        else:
            m, msr = mono, sr
        try:
            m = resample(m, msr, 22050)
            (b, d), _ = on_device(
                rt,
                beat_id,
                p,
                ctx,
                lambda d: Beats(beat_id, d),
                lambda net: net(m, ctx.sub(0.82, 0.99)),
                lambda y: "no beats" if len(m) > 30 * 22050 and not len(y[0]) else None,
            )
            beats, down = [round(v * 1000) for v in b], [round(v * 1000) for v in d]
            bpm = bpm or tempo(b)
        except (GpuOutOfMemory, ModelFailed) as e:  # pitch and notes matter more
            log.warning("no beats: %s", e)
    ctx.progress(1.0)
    return {
        "f0": {
            "hop_ms": HOP_MS,
            "cents": np.clip(np.round(midi * 100), 0, 12800).astype(int).tolist(),
            "rms_db": np.clip(np.round(act.db[:n]), -120, 0).astype(int).tolist(),
        },
        "notes": notes,
        "bpm": bpm,
        "beats_ms": beats,
        "downbeats_ms": down,
        "talk_ms": act.talk(),
        "note_model": note_id,
    }
