"""Recognises sung lyrics with a time for every token."""

from __future__ import annotations

import logging
import re
import unicodedata
import zlib

import numpy as np

from .. import audio, text
from ..context import Ctx
from ..errors import GpuOutOfMemory, ModelFailed
from ..manifest import installed, manifest, require, resolve
from ..runtime import Adaptive, Runtime
from ..vad import Activity, activity, phrases
from .align import STYLE, listened, on_aligner, place
from .asr import SR, Heard, on_asr
from .detect import vote

log = logging.getLogger("kara.transcribe")
LANGS = ("zh", "yue", "nan", "ja", "ko", "en", "other")

# Sentences recognisers invent for music without words. Compared without spaces and punctuation.
_INVENTED = re.compile(
    r"(字幕(由|by|製作|制作|志愿者|志願者|組|组)|请不吝点赞|請不吝點贊|訂閱轉發|订阅转发|明镜与点点|谢谢观看|謝謝觀看|感謝觀看|感谢观看|ご視聴ありがとうございました|チャンネル登録|시청해주셔서감사합니다|구독과좋아요"
    r"|mbc뉴스|thankyouforwatching|thanksforwatching|subtitlesby|amaraorg|pleasesubscribe|likeandsubscribe)",
    re.I,
)


def squash(s: str) -> str:
    return "".join(c for c in unicodedata.normalize("NFKC", s).lower() if c.isalnum())


def implausible(h: Heard, voiced_ms: int) -> str | None:
    """Why a result should not be trusted, or None."""
    s = squash(h.text)
    if not s:
        return "empty"
    if _INVENTED.search(s) and len(s) < 60:
        return "known invention"
    n = len(text.tokenize(h.text))
    if n / max(voiced_ms, 300) * 1000 > 11:
        return "too many words for the time"
    if h.cut or (len(s) > 80 and len(s.encode()) / len(zlib.compress(s.encode())) > 6):
        return "repetition loop"
    if h.confidence < 0.3:
        return "low confidence"
    return None


def shorten_loops(s: str, keep: int = 4, limit: int = 12) -> str:
    """Repeats of one short unit beyond what anyone sings are cut down."""
    return re.sub(r"(.{1,12}?)\1{%d,}" % (limit - 1), lambda m: m.group(1) * keep, s)


def transcribe(rt: Runtime, p: dict, ctx: Ctx) -> dict:
    """params: input, lang?, model?, device?, wait_vram_s?, tier?"""
    x = audio.load_mono(p["input"], SR)
    act = activity(rt, x)
    parts = phrases(act)
    lang = p.get("lang") if p.get("lang") in LANGS else None
    mid = resolve(f"asr.{lang or 'other'}", p.get("model"), p.get("tier"))
    ctx.progress(0.03)
    if not parts:
        return {"lang": lang or "other", "segments": [], "model": mid}
    clips = [x[a * SR // 1000 : b * SR // 1000] for a, b in parts]
    voiced = [int(act.on[a // 10 : b // 10].sum()) * 10 for a, b in parts]

    def first(asr) -> list[Heard]:
        ctx.progress(0.12)
        return _batches(asr, mid, clips, lang, ctx.sub(0.12, 0.7))

    def nothing(heard: list[Heard]) -> str | None:
        useless = all(implausible(h, v) for h, v in zip(heard, voiced))
        return "no phrase can be understood" if useless else None

    heard = on_asr(rt, mid, p, ctx, first, nothing)

    # Second chance for suspicious phrases: alone and in halves.
    result: list[tuple[int, int, Heard]] = []
    for i, ((a, b), h) in enumerate(zip(parts, heard)):
        why = implausible(h, voiced[i])
        if why is None:
            result.append((a, b, h))
            continue
        pieces = _halves(act, a, b) if b - a > 6000 else [(a, b)]
        kept = 0
        if why != "empty" or voiced[i] > 1500:
            again_clips = [x[c * SR // 1000 : d * SR // 1000] for c, d in pieces]
            again = on_asr(
                rt,
                mid,
                p,
                ctx,
                lambda asr: _batches(asr, mid, again_clips, lang, ctx.sub(0.7, 0.7)),
            )
            for (c, d), g in zip(pieces, again):
                if implausible(g, int(act.on[c // 10 : d // 10].sum()) * 10) is None:
                    result.append((c, d, g))
                    kept += 1
        log.info("phrase at %d ms: %s; kept %d of %d on retry", a, why, kept, len(pieces))
    for _, _, h in result:
        h.text = " ".join(shorten_loops(h.text).split())
    ctx.progress(0.75)

    main = lang or vote([(h.lang, b - a) for a, b, h in result])[0]
    segs = _timed(rt, p, x, act, result, main, ctx)
    ctx.progress(1.0)
    return {"lang": main, "segments": segs, "model": mid}


def _halves(act: Activity, a: int, b: int) -> list[tuple[int, int]]:
    i, j = (a + (b - a) // 4) // 10, (b - (b - a) // 4) // 10
    mid = (i + int(np.argmin(np.convolve(act.db[i:j], np.ones(10), "same")))) * 10
    return [(a, mid), (mid, b)]


def _batches(asr, mid: str, clips: list[np.ndarray], lang, ctx: Ctx) -> list[Heard]:
    order = sorted(range(len(clips)), key=lambda i: -len(clips[i]))  # similar lengths together
    ladder, out, at = Adaptive(list(asr.BATCH), mid), [None] * len(clips), 0
    while at < len(order):
        ctx.check()
        ids = order[at : at + ladder.size]
        try:
            for i, h in zip(ids, asr([clips[i] for i in ids], lang, ctx)):
                out[i] = h
        except Exception as e:
            ladder.shrink(e)
            Runtime.trim()
            continue
        at += len(ids)
        ctx.progress(at / len(order), at, len(order))
    if any(h is None for h in out):
        raise ModelFailed(f"{mid}: missing results")
    return out


def _timed(rt: Runtime, p: dict, x, act: Activity, result, main: str, ctx: Ctx) -> list[dict]:
    """Token times: the recogniser's own, else a CTC model if one is installed, else an estimate."""
    want = [i for i, (_, _, h) in enumerate(result) if len(h.spans) != len(text.tokenize(h.text))]
    times: dict[int, list[tuple[int, int, float]]] = {
        i: [(a + s, a + e, c) for s, e, c in h.spans]
        for i, (a, b, h) in enumerate(result)
        if i not in want
    }
    if want:
        try:
            got = _by_aligner(rt, p, x, act, [result[i] for i in want], main, ctx)
            times.update(zip(want, got))
        except (_NoAligner, GpuOutOfMemory, ModelFailed) as e:  # the words themselves are fine
            log.warning("%s; token times are estimates", e)
            for i in want:
                a, b, h = result[i]
                times[i] = _estimate(act, a, b, h.text)
    out = []
    for i, (a, b, h) in enumerate(result):
        out += _lines(h, times[i], act, main)
    return out


class _NoAligner(Exception):
    pass


def _by_aligner(rt, p, x, act, items, main, ctx) -> list[list[tuple[int, int, float]]]:
    want = manifest()["defaults"].get(p.get("tier") or "max", {}).get(f"align.{main}")
    options = [i for i in (want, "w2v-bert-lyrics", "mms-fa") if i and i in STYLE and installed(i)]
    if not options:
        raise _NoAligner("no alignment model is installed")
    require(options[0])
    # Only what `place` needs to know, without the network.
    net = on_aligner(rt, main, p, ctx, options[0], listened(x, ctx.sub(0.78, 0.97)), x)
    logp = net.logp
    lines = [
        {
            "id": i,
            "tokens": [w for w, _, _ in text.tokenize(h.text)],
            "start_ms": a,
            "end_ms": b,
            "lang": h.lang or main,
        }
        for i, (a, b, h) in enumerate(items)
    ]
    res = place(net, logp, act, lines, main, ctx, trust=True)
    return [[(t["start_ms"], t["end_ms"], t["confidence"]) for t in line["tokens"]] for line in res]


def _estimate(act: Activity, a: int, b: int, s: str) -> list[tuple[int, int, float]]:
    """Tokens spread over the sung part of the phrase in proportion to their length."""
    toks = [w for w, _, _ in text.tokenize(s)]
    size = np.array([1.0 if text.has_cjk(w) else max(1.0, len(w) / 2.5) for w in toks])
    at = np.concatenate(([0.0], np.cumsum(size) / max(size.sum(), 1e-9)))
    on = np.flatnonzero(act.on[a // 10 : b // 10])
    if len(on) == 0:
        on = np.arange(max(1, (b - a) // 10))
    ms = [int(a + on[min(len(on) - 1, int(f * (len(on) - 1)))] * 10) for f in at]
    return [(s0, max(s0 + 20, s1), 0.2) for s0, s1 in zip(ms, ms[1:])]


def _lines(h: Heard, times: list[tuple[int, int, float]], act: Activity, main: str) -> list[dict]:
    """Splits one phrase into lyric lines at pauses and punctuation."""
    toks = text.tokenize(h.text)
    cuts, start = [], 0
    for i in range(1, len(toks)):
        gap = times[i][0] - times[i - 1][1]
        silent = act.on[times[i - 1][1] // 10 : max(times[i][0] // 10, times[i - 1][1] // 10 + 1)]
        rest = int((~silent).sum()) * 10 if len(silent) else 0
        mark = bool(re.search(r"[,.!?;:，。！？；：、…\n]", h.text[toks[i - 1][2] : toks[i][1]]))
        length = times[i][0] - times[start][0]
        if (
            rest >= 700
            or (mark and (rest >= 150 or gap >= 400 or length >= 3500))
            or (length >= 9000 and (rest >= 100 or gap >= 250))
        ):
            cuts.append(i)
            start = i
    out = []
    for a, b in zip([0, *cuts], [*cuts, len(toks)]):
        if a == b:
            continue
        s = h.text[toks[a][1] : toks[b][1] if b < len(toks) else len(h.text)].strip(
            " ,.，。、;；:："
        )
        tokens = [
            {
                "text": toks[i][0],
                "start_ms": times[i][0],
                "end_ms": times[i][1],
                "confidence": round(times[i][2] * h.confidence, 3),
            }
            for i in range(a, b)
        ]
        for t, n in zip(tokens, tokens[1:]):
            t["end_ms"] = max(t["start_ms"], min(t["end_ms"], n["start_ms"]))
        out.append(
            {
                "start_ms": tokens[0]["start_ms"],
                "end_ms": tokens[-1]["end_ms"],
                "text": s,
                "tokens": tokens,
                "lang": h.lang or main,
                "confidence": round(h.confidence, 3),
            }
        )
    return out
