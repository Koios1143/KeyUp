"""Puts lyric tokens on the time axis with CTC forced alignment."""

from __future__ import annotations

import json
import logging
import os
import re
from dataclasses import dataclass

import numpy as np

from .. import audio, ctc, text
from ..context import Ctx

from ..errors import GpuOutOfMemory, InvalidInput, ModelFailed
from ..manifest import installed, manifest, require, resolve
from ..runtime import Adaptive, Runtime, hf, on_device, torch
from ..vad import HOP, Activity, activity

log = logging.getLogger("kara.align")
SR = 16000
LANGS = ("zh", "yue", "nan", "ja", "en", "ko", "other")
STYLE = {
    "mms-fa": "roman",
    "wav2vec2-ja": "kana",
    "hubert-en": "upper",
    "w2v-bert-lyrics": "lyrics",
}
# CTC models answer a little late. Median lateness on two English songs with hand-made word times
# (BENCHMARK.md).
SHIFT_MS = {"mms-fa": -15, "wav2vec2-ja": -15, "hubert-en": -25, "w2v-bert-lyrics": -40}


class Aligner:
    """Frame-wise symbol probabilities from a CTC model."""

    def __init__(self, model_id: str, device: str):
        tf = hf()

        t, path = torch(), require(model_id)
        self.id, self.device, self.style = model_id, device, STYLE[model_id]
        self.vocab = json.loads((path / "vocab.json").read_text("utf-8"))
        self.blank = 0
        self.dtype = t.float16 if device == "cuda" else t.float32
        self.bert = self.style == "lyrics"
        cls = (
            tf.Wav2Vec2BertForCTC
            if self.bert
            else tf.HubertForCTC
            if model_id == "hubert-en"
            else tf.Wav2Vec2ForCTC
        )
        self.net = (
            cls.from_pretrained(
                str(path),
                dtype=self.dtype,
                local_files_only=True,
                attn_implementation="eager" if self.bert else "sdpa",
            )
            .eval()
            .to(device)
        )
        self.features = (
            tf.SeamlessM4TFeatureExtractor.from_pretrained(str(path), local_files_only=True)
            if self.bert
            else None
        )
        self.sep = self.vocab.get("|")

    def _run(self, x: np.ndarray) -> np.ndarray:
        t = torch()
        if self.bert:
            f = self.features(x, sampling_rate=SR, return_tensors="pt")
            arg = {
                "input_features": f["input_features"].to(self.device, self.dtype),
                "attention_mask": f["attention_mask"].to(self.device),
            }
        else:
            v = (x - x.mean()) / np.sqrt(x.var() + 1e-7)
            arg = {
                "input_values": t.from_numpy(v.astype(np.float32))[None].to(self.device, self.dtype)
            }
        with t.inference_mode():
            y = self.net(**arg).logits[0].float().log_softmax(-1).cpu().numpy()
        if not np.isfinite(y).all():
            raise ModelFailed(f"{self.id}: the model returned invalid numbers")
        return y

    def emissions(self, x: np.ndarray, ctx: Ctx) -> np.ndarray:
        """Log-probabilities at 50 frames per second for the whole signal."""
        frames = max(1, len(x) // 320)
        out = np.zeros((frames, 0), np.float32)
        ladder, pos, ctxt = (
            Adaptive([1000, 700, 400], self.id),
            0,
            100,
        )  # frames; 2 s of context each side
        while pos < frames:
            size = ladder.size
            a, b = max(0, pos - ctxt), min(frames, pos + size + ctxt)
            piece = x[a * 320 : b * 320 + 80]
            if len(piece) < 1600:
                piece = np.pad(piece, (0, 1600 - len(piece)))
            if np.abs(piece).max() < 1e-4:
                y = None
            else:
                try:
                    y = self._run(piece)
                except Exception as e:
                    ladder.shrink(e)
                    Runtime.trim()
                    continue
            if y is not None and out.shape[1] == 0:
                out = np.full((frames, y.shape[1]), -20.0, np.float32)
                out[:, self.blank] = 0.0
            end = min(frames, pos + size)
            if y is not None:
                y = y[pos - a : end - a]
                out[pos : pos + len(y)] = y
            pos = end
            ctx.progress(pos / frames)
        return out


@dataclass
class Heard:
    """What a model made of a recording, with everything about the model that is needed to work with it."""

    id: str
    style: str
    vocab: dict[str, int]
    blank: int
    sep: int | None
    bert: bool
    logp: np.ndarray


# The same recording is often asked about two or three times in a row, and listening is what takes
# the time.
KEEP_BYTES = 512 << 20
_kept: dict[tuple, Heard] = {}


def forget() -> None:
    _kept.clear()


def listen(
    rt: Runtime, lang: str, p: dict, mid: str, ctx: Ctx, x: np.ndarray | None = None
) -> Heard:
    st = os.stat(p["input"])
    key = (str(p["input"]), st.st_mtime_ns, st.st_size, mid)
    if (h := _kept.pop(key, None)) is None:
        x = audio.load_mono(p["input"], SR) if x is None else x
        h = on_aligner(rt, lang, p, ctx, mid, listened(x, ctx.sub(0.4, 1.0)), x)
        h.logp = h.logp.astype(np.float16)
    _kept[key] = h
    while len(_kept) > 1 and sum(k.logp.nbytes for k in _kept.values()) > KEEP_BYTES:
        _kept.pop(next(iter(_kept)))
    return h


def _models(p: dict, lang: str) -> list[str]:
    """The model to use and the installed ones that may be asked as well."""
    first = resolve(f"align.{lang}", p.get("model"), p.get("tier"))
    if not p.get("second_opinions", True):
        return [first]
    free = p.get("tier") != "commercial"
    return [first] + [
        m["id"]
        for m in manifest()["models"]
        if m["id"] != first
        and m["id"] in STYLE
        and f"align.{lang}" in m["tasks"]
        and (free or m["commercial_use"])
        and installed(m["id"])
    ][:2]


def listened(x: np.ndarray, ctx: Ctx):
    """What to do with an aligner to find out what is sung in `x`."""

    def work(net: Aligner) -> Heard:
        ctx.progress(0.0)
        logp = net.emissions(x, ctx)
        return Heard(net.id, net.style, net.vocab, net.blank, net.sep, net.bert, logp)

    return work


def on_aligner(
    rt: Runtime, lang: str, params: dict, ctx: Ctx, model: str, work, x: np.ndarray
) -> Heard:
    """The result of `work(aligner)` for the recording `x`, see `on_device`."""
    mid = resolve(f"align.{lang}", model, params.get("tier"))
    if mid not in STYLE:
        raise InvalidInput(f"{mid} is not an alignment model")
    require(mid)

    def nothing(h: Heard) -> str | None:
        loud = float(np.sqrt(np.mean(np.square(x)))) > 1e-2 if len(x) else False
        return "no sound of speech" if loud and (h.logp.argmax(1) == h.blank).all() else None

    return on_device(rt, mid, params, ctx, lambda d: Aligner(mid, d), work, nothing)[0]


def align(rt: Runtime, p: dict, ctx: Ctx) -> dict:
    """params: input, lang, lines, voices?, pair?, model?, second_opinions? (default true), device?, wait_vram_s?, tier?

    One model sometimes slips on a held or slurred word, each on different ones. Every other
    installed alignment model for the language (two at most) is therefore asked as well, and
    each token gets the median of the answers.

    A line may bring `kana`: hiragana per token, or null, where its reading is not the usual one.

    A line may bring `voice`, the name of who sings it; without one everybody does. One path through the audio
    cannot be in two lines at once, so singers whose lines overlap also get a path of their own, over the same
    audio and over their own stem if `voices` {name: path} has it. Every line takes what fits it best.

    `pair` are two stems of which nobody knows whose they are, or whether they stay the same person. Every singer is
    looked for in both, and a line with a `voice` says in `fits` how well it was found in each.
    """
    lang, lines = p.get("lang") or "other", p.get("lines")
    if lang not in LANGS:
        lang = "other"
    if not isinstance(lines, list) or not all(
        isinstance(l, dict) and isinstance(l.get("tokens"), list) for l in lines
    ):
        raise InvalidInput("lines must be a list of {id, text, tokens}")
    x = audio.load_mono(p["input"], SR)
    if not lines:
        return {"lines": []}
    ids = _models(p, lang)
    act = activity(rt, x)
    results, used = [], []
    alone = _alone(lines)
    own = {v: f for v, f in (p.get("voices") or {}).items() if v in alone}
    stems = {v: audio.load_mono(f, SR) for v, f in own.items()}
    levels = {v: activity(rt, s) for v, s in stems.items()}
    pair = [(f, audio.load_mono(f, SR)) for f in p.get("pair") or []] if alone else []
    pair = [(f, s, activity(rt, s)) for f, s in pair]
    single: dict[tuple[str, bool | int], list[list[dict]]] = {}
    for k, mid in enumerate(ids):
        sub = ctx.sub(0.02 + 0.97 * k / len(ids), 0.02 + 0.97 * (k + 1) / len(ids))
        try:
            net = listen(rt, lang, p, mid, sub.sub(0.0, 0.9), x)
            logp = net.logp.astype(np.float32)
            results.append(place(net, logp, act, lines, lang, sub))
            used.append(mid)
            for v, mine in alone.items():
                part = [lines[i] for i in mine]
                single.setdefault((v, False), []).append(place(net, logp, act, part, lang, sub))
                if v in stems:
                    h = listen(rt, lang, p | {"input": own[v]}, mid, sub.sub(0.9, 1.0), stems[v])
                    single.setdefault((v, True), []).append(
                        place(h, h.logp.astype(np.float32), levels[v], part, lang, sub)
                    )
            for n, (f, s, loud) in enumerate(pair, 2):
                h = listen(rt, lang, p | {"input": f}, mid, sub.sub(0.9, 1.0), s)
                heard = h.logp.astype(np.float32)
                for v, mine in alone.items():
                    single.setdefault((v, n), []).append(
                        place(h, heard, loud, [lines[i] for i in mine], lang, sub)
                    )
        except (ModelFailed, GpuOutOfMemory) as e:
            if k == 0:
                raise
            log.warning("no second opinion from %s: %s", mid, e)
        finally:
            net = None
    ctx.progress(1.0)
    one = lambda r: r[0] if len(r) == 1 else agree(r)
    out = one(results)
    single = {k: one(r) for k, r in single.items()}
    for (v, stem), found in single.items():
        _take_better(lines, out, alone[v], found, v, bool(stem))
    for v, mine in alone.items() if pair else ():
        for i, *found in zip(mine, single[v, 2], single[v, 3]):
            if lines[i].get("voice") == v and out[i]["tokens"]:
                near = [
                    f["tokens"]
                    and abs(f["tokens"][0]["start_ms"] - out[i]["tokens"][0]["start_ms"]) < NEAR_MS
                    for f in found
                ]
                out[i] = out[i] | {
                    "fits": [round(_sure(f), 3) if ok else 0.0 for f, ok in zip(found, near)]
                }
    return {"lines": out, "models": used}


def _alone(lines: list[dict]) -> dict[str, list[int]]:
    """Lines of each singer in order of time, with those that everybody sings to hold on to."""
    names = sorted({l["voice"] for l in lines if l.get("voice")})
    if len(names) < 2:
        return {}
    timed = all(l.get("start_ms") is not None for l in lines)
    order = (
        sorted(range(len(lines)), key=lambda i: lines[i]["start_ms"])
        if timed
        else range(len(lines))
    )
    return {v: [i for i in order if lines[i].get("voice") in (None, v)] for v in names}


# A path of its own has more freedom, so it has to fit clearly better.
BETTER = 0.05
NEAR_MS = 2000  # the same words found elsewhere are another line


def _sure(l: dict) -> float:
    return float(np.mean([t["confidence"] for t in l["tokens"]] or [0.0]))


def _take_better(
    lines: list[dict], out: list[dict], mine: list[int], found: list[dict], voice: str, stem: bool
) -> None:
    def span(l):
        return l["tokens"][0]["start_ms"], l["tokens"][-1]["end_ms"]

    others = [
        span(out[i])
        for i, l in enumerate(lines)
        if l.get("voice") not in (None, voice) and l["tokens"]
    ]
    others += [
        (l["start_ms"], l["end_ms"])
        for l in lines
        if l.get("voice") not in (None, voice) and l.get("start_ms") is not None and l.get("end_ms")
    ]
    for i, new in zip(mine, found):
        if lines[i].get("voice") != voice or not new["tokens"]:
            continue
        a, b = span(new)
        # Over the common audio only where the one path had to choose between two lines.
        if (stem or any(min(b, d) > max(a, c) for c, d in others)) and _sure(new) > _sure(
            out[i]
        ) + BETTER:
            out[i] = new


# Nats per symbol by which a longer reading fits worse although it is the right one: singers swallow
# sounds, and
# the Japanese model would rather write kanji. Measured on eight songs. Models that are not here
# cannot judge readings.
LENGTH = {"mms-fa": 0.3, "wav2vec2-ja": 3.0}
CONTEXT = 3  # tokens on each side that are scored along with a word
PAD_MS = 600  # a wrong reading often starts or ends in the wrong place
NEVER = -1e4


def readings(rt: Runtime, p: dict, ctx: Ctx) -> dict:
    """params: input, lang, lines [{tokens: [{start_ms, end_ms, kana}]}], choices [{line, tokens: [a, b], readings}], model?, tier?

    How well each reading of a word fits the recording, by every model that can tell: `scores` in nats,
    corrected for length, and `fit`, the distance per symbol from the best the model could have written.
    """
    lang, lines, out = p.get("lang") or "other", p["lines"], []
    if lang != "ja":
        raise InvalidInput("only Japanese readings can be judged")
    ids = [m for m in _models(p, lang) if m in LENGTH and installed(m)]
    spans = [_window(lines, c) for c in p["choices"]]
    for k, mid in enumerate(ids):
        sub = ctx.sub(k / len(ids), (k + 1) / len(ids))
        try:
            h = listen(rt, lang, p, mid, sub.sub(0.0, 0.8))
        except (ModelFailed, GpuOutOfMemory) as e:
            log.warning("readings are judged without %s: %s", mid, e)
            continue
        got = []
        for i, (c, (before, after, a, b)) in enumerate(zip(p["choices"], spans)):
            sub.progress(0.8 + 0.2 * i / len(spans))
            got.append(
                _judge(
                    h,
                    h.logp[a // 20 : max(a // 20 + 1, b // 20)].astype(np.float32),
                    [before + r + after for r in c["readings"]],
                )
            )
        out.append(
            {
                "model": mid,
                "exact": h.style == "roman",
                "scores": [g[0] for g in got],
                "fit": [g[1] for g in got],
            }
        )
    ctx.progress(1.0)
    return {"models": out}


def _window(lines: list[dict], choice: dict) -> tuple[str, str, int, int]:
    """Kana before and after a word, and the stretch of time (ms) in which all of it is sung."""
    toks, (i, j) = lines[choice["line"]]["tokens"], choice["tokens"]
    a, b = i, j
    while a > 0 and i - a < CONTEXT and toks[a - 1].get("kana") is not None:
        a -= 1
    while b < len(toks) and b - j < CONTEXT and toks[b].get("kana") is not None:
        b += 1
    start, end = toks[a]["start_ms"], toks[b - 1]["end_ms"]
    others = [t for l in lines for t in l["tokens"] if t["end_ms"] > t["start_ms"]]
    left = max((t["end_ms"] for t in others if t["end_ms"] <= start), default=0)
    right = min((t["start_ms"] for t in others if t["start_ms"] >= end), default=end + PAD_MS)
    before, after = ("".join(t["kana"] for t in ts) for ts in (toks[a:i], toks[j:b]))
    return (
        before,
        after,
        max(0, min(start - 60, max(left, start - PAD_MS))),
        max(end + 60, min(right, end + PAD_MS)),
    )


def _judge(h: Heard, logp: np.ndarray, kana: list[str]) -> tuple[list[float], list[float]]:
    t = torch()
    ids = [
        [
            h.vocab[c]
            for c in (re.sub("[^a-z]", "", text.kana_roman(k)) if h.style == "roman" else k)
            if c in h.vocab
        ]
        for k in kana
    ]
    if logp.size == 0:  # silent track
        return [0.0] * len(kana), [NEVER] * len(kana)
    n = np.array([max(1, len(s)) for s in ids])
    labels = t.zeros((len(ids), int(n.max())), dtype=t.long)
    for row, s in zip(labels, ids):
        row[: len(s)] = t.tensor(s, dtype=t.long)
    lp = t.from_numpy(logp).log_softmax(-1)
    # Every reading runs over the same frames.
    loss = t.nn.functional.ctc_loss(
        lp[:, None].expand(-1, len(ids), -1),
        labels,
        t.full((len(ids),), len(lp)),
        t.tensor([len(s) for s in ids]),
        blank=h.blank,
        reduction="none",
    )
    ll = np.maximum(np.nan_to_num(-loss.numpy(), nan=NEVER, neginf=NEVER), NEVER)
    fit = (ll - float(lp.max(-1).values.sum())) / n
    return [round(float(v), 2) for v in ll + LENGTH[h.id] * n], [round(float(v), 2) for v in fit]


CLOSE_MS = 200


def agree(results: list[list[dict]]) -> list[dict]:
    """Median of several alignments of the same lines, the primary model's first.

    Two answers have no majority: they are averaged only when close, otherwise the primary
    model's answer stands and the low confidence tells of the conflict.
    """
    out = []
    for lines in zip(*results):
        toks = []
        for t in zip(*(l["tokens"] for l in lines)):
            near = sorted(abs(v["start_ms"] - t[0]["start_ms"]) for v in t)[1]
            if len(t) == 2 and near > CLOSE_MS:
                toks.append({**t[0], "confidence": round(_belief(t[0]["confidence"], near), 3)})
                continue
            a, b = (int(np.median([v[k] for v in t])) for k in ("start_ms", "end_ms"))
            near = sorted(abs(v["start_ms"] - a) for v in t)[
                1
            ]  # distance to the closest other opinion
            conf = float(np.median([v["confidence"] for v in t]))
            toks.append(
                {"start_ms": a, "end_ms": max(a, b), "confidence": round(_belief(conf, near), 3)}
            )
        for t, n in zip(toks, toks[1:]):
            n["start_ms"] = max(t["start_ms"], n["start_ms"])
            n["end_ms"] = max(n["start_ms"], n["end_ms"])
            t["end_ms"] = max(t["start_ms"], min(t["end_ms"], n["start_ms"]))
        out.append({"id": lines[0]["id"], "tokens": toks})
    return out


def _belief(conf: float, spread_ms: float) -> float:
    """Independent models rarely make the same mistake, so agreement counts as much as probability."""
    return 0.5 * conf + 0.5 * float(np.exp(-spread_ms / 250)) if conf > 0 else 0.0


def place(
    net: Aligner | Heard,
    logp: np.ndarray,
    act: Activity,
    lines: list[dict],
    lang: str,
    ctx: Ctx,
    trust: bool = False,
) -> list[dict]:
    """Aligns lines against emissions. trust: the line times come from this very recording."""
    t_n = len(logp)
    if logp.shape[1] == 0:  # silent track
        return [_spread(l, _bounds(l, len(act.db) * HOP), 0.0) for l in lines]
    labels: list[int] = []
    owner: list[tuple[int, int] | None] = []  # (line, token) per label
    first_of_line: set[int] = set()
    for li, line in enumerate(lines):
        syms = text.symbols(
            [str(t) for t in line["tokens"]],
            line.get("lang") or lang,
            net.style,
            net.vocab,
            line.get("kana"),
        )
        start = len(labels)
        for ti, s in enumerate(syms):
            if s and net.sep is not None and net.bert and labels:
                labels.append(net.sep)
                owner.append(None)
            labels += [ctc.STAR if c == text.STAR else net.vocab[c] for c in s]
            owner += [(li, ti)] * len(s)
        if len(labels) > start:
            first_of_line.add(start)
    if not any(owner):
        return [_spread(l, _bounds(l, len(act.db) * HOP), 0.0) for l in lines]

    sung = _to_frames(act.on, t_n)
    near = np.convolve(sung, np.ones(9), "same") > 0  # 80 ms of tolerance around sung regions
    e = logp.copy()
    keep = np.zeros(e.shape[1], bool)
    keep[net.blank] = True
    if net.sep is not None:
        keep[net.sep] = True
    e[np.ix_(~near, ~keep)] -= 6.0
    e = ctc.extend(e, net.blank)

    whole = ctc.align(e, labels, net.blank, gaps=first_of_line, check=ctx.check)
    ctx.check()
    best = whole
    prior = _windows(lines, owner, t_n)
    if prior:
        lo, hi = prior
        local = ctc.align(e, labels, net.blank, lo, hi, first_of_line, ctx.check)
        # The global path is never worse in likelihood; it wins only when clearly better,
        # which means the line times belong to another recording.
        if local is not None and (
            trust or whole is None or _fit(local, owner) >= _fit(whole, owner) - 0.35
        ):
            best = local
        else:
            log.info("line times do not fit the audio; aligned without them")
    if best is None:
        raise InvalidInput("the text is too long for this audio")
    # Raw probabilities differ between models: correct words score 0.1 in one and 0.9 in another.
    sure = net.id == "hubert-en" or (net.id == "w2v-bert-lyrics" and lang == "en")
    return _collect(lines, owner, best, act, SHIFT_MS[net.id], 1.0 if sure else 0.35)


def _fit(s: ctc.Spans, owner: list) -> float:
    keep = np.array([o is not None for o in owner])
    return float(np.maximum(s.score[keep], -8).mean())


def _to_frames(mask: np.ndarray, n: int) -> np.ndarray:
    i = np.minimum((np.arange(n) * 20 + 10) // HOP, len(mask) - 1)
    return mask[i].astype(np.float32)


def _bounds(line: dict, end: int) -> tuple[int, int]:
    a = int(line.get("start_ms") or 0)
    b = line.get("end_ms")
    return a, int(b) if b and b > a else min(end, a + 5000)


def _windows(
    lines: list[dict], owner: list, t_n: int, pad_ms: int = 1500
) -> tuple[np.ndarray, np.ndarray] | None:
    """Frame windows from line times. Lines without times may lie anywhere between their neighbours."""
    known = [l.get("start_ms") is not None for l in lines]
    if not any(known):
        return None
    n, end = len(lines), t_n * 20
    lo, hi = np.zeros(n), np.full(n, end, float)
    for i, l in enumerate(lines):
        if not known[i]:
            continue
        lo[i] = l["start_ms"] - pad_ms
        stop = l.get("end_ms")
        nxt = next(
            (
                m["start_ms"]
                for m in lines[i + 1 :]
                if m.get("start_ms") is not None and m["start_ms"] > l["start_ms"]
            ),
            None,
        )
        if stop is None or stop <= l["start_ms"]:
            stop = nxt if nxt is not None else end
        elif nxt is not None and nxt > stop:  # line ends are often guessed too early
            stop = min(nxt, stop + 3000)
        hi[i] = stop + pad_ms
    line_of, cur = [], next(o[0] for o in owner if o)
    for o in owner:
        cur = o[0] if o else cur
        line_of.append(cur)
    k = np.array(line_of)
    a = np.clip(lo[k] // 20, 0, t_n - 1).astype(np.int64)
    b = np.clip(np.ceil(hi[k] / 20), 1, t_n).astype(np.int64)
    return a, b


def _collect(
    lines: list[dict], owner: list, s: ctc.Spans, act: Activity, shift: int, soft: float
) -> list[dict]:
    spans: dict[tuple[int, int], list] = {}
    order: list[tuple[int, int]] = []
    for k, o in enumerate(owner):
        if o is None:
            continue
        if o not in spans:
            spans[o] = [int(s.start[k]), int(s.end[k]), []]
            order.append(o)
        spans[o][1] = int(s.end[k])
        spans[o][2].append(float(s.score[k]))
    times = {}
    for i, o in enumerate(order):
        a, b, sc = spans[o]
        a_ms, b_ms = max(0, a * 20 + shift), max(0, b * 20 + shift)
        nxt = max(0, spans[order[i + 1]][0] * 20 + shift) if i + 1 < len(order) else None
        end = _sustain(act, a_ms, b_ms, nxt, same_line=nxt is not None and order[i + 1][0] == o[0])
        times[o] = (
            a_ms,
            max(end, a_ms + 20),
            round(float(np.exp(soft * np.mean(np.maximum(sc, -12)))), 3),
        )
    out = []
    for li, line in enumerate(lines):
        n = len(line["tokens"])
        got = [times.get((li, ti)) for ti in range(n)]
        if not any(got):
            out.append(_spread(line, _bounds(line, len(act.db) * HOP), 0.0))
            continue
        toks = []
        for ti in range(n):
            if got[ti]:
                a, b, c = got[ti]
            else:  # punctuation sits at the end of the previous token
                near = next((g for g in reversed(got[:ti]) if g), None)
                follow = next((g for g in got[ti:] if g), None)
                at = near[1] if near else follow[0]
                a, b, c = at, at, (near or follow)[2]
            toks.append({"start_ms": a, "end_ms": b, "confidence": c})
        out.append({"id": line.get("id"), "tokens": toks})
    return out


def _sustain(act: Activity, start: int, end: int, nxt: int | None, same_line: bool) -> int:
    """End of a token: CTC marks only the first part of a held vowel, so follow the level."""
    limit = nxt if nxt is not None else len(act.db) * HOP
    if limit <= end:
        return limit
    if same_line and limit - end <= 120:  # legato
        return limit
    i, stop = min(end // HOP, len(act.db) - 1), min(limit // HOP, len(act.db))
    peak = float(act.db[max(0, start // HOP) : i + 1].max(initial=-120))
    low = peak
    for j in range(i, stop):
        d = float(act.db[j])
        if not act.on[j] and not act.on[j : j + 6].any() or d < peak - 24:
            return max(end, j * HOP)
        low = min(low, d)
        if not same_line and low < peak - 12 and d > low + 9:  # a new sound that is not in the text
            return max(end, j * HOP)
        peak = max(peak - 0.05, d)
    return limit if not same_line or limit - end < 6000 else end + 6000


def _spread(line: dict, bounds: tuple[int, int], conf: float) -> dict:
    """Even split, for lines nothing could be aligned to."""
    a, b = bounds
    n = max(1, len(line["tokens"]))
    cut = [a + (b - a) * i // n for i in range(n + 1)]
    return {
        "id": line.get("id"),
        "tokens": [
            {"start_ms": cut[i], "end_ms": cut[i + 1], "confidence": conf}
            for i in range(len(line["tokens"]))
        ],
    }
