"""Which language is sung."""

from __future__ import annotations

from collections import defaultdict

import numpy as np

from .. import audio
from ..context import Ctx
from ..errors import InvalidInput
from ..manifest import require, resolve
from ..runtime import Runtime, apply_weights, finite, half, load_checkpoint, on_device, torch
from ..vad import activity, kaldi_fbank, phrases
from .asr import SR, on_asr


def vote(items: list[tuple[str | None, float]]) -> tuple[str, float]:
    """Weighted majority. English inside an Asian-language song does not outvote it."""
    w: dict[str, float] = defaultdict(float)
    for lang, weight in items:
        if lang:
            w[lang] += weight
    if not w:
        return "other", 0.0
    total = sum(w.values())
    best = max(w, key=w.get)
    if best == "en":
        other = max((k for k in w if k not in ("en", "other")), key=w.get, default=None)
        if other and w[other] > 0.35 * total:
            best = other
    return best, w[best] / total


class FireRedLid:
    LANGS = ("en", "zh", "ja", "ko")

    def __init__(self, model_id: str, device: str):
        from ..nets.firered import FireRedAed

        path = require(model_id)
        self.path, self.device, self.dtype = (
            path,
            device,
            half(device),
        )
        ck = load_checkpoint(path / "model.pth.tar")
        net = FireRedAed(ck["args"], lid=True)
        apply_weights(
            net,
            ck["model_state_dict"],
            ("encoder.positional", "lid_decoder.positional", "decoder.", "ctc."),
        )
        self.net = net.eval().to(device, self.dtype)
        self.index = {
            line.split()[0]: i
            for i, line in enumerate((path / "dict.txt").read_text("utf-8").splitlines())
            if line.strip()
        }

    def __call__(self, clip: np.ndarray) -> dict[str, float]:
        """Probability of each language we handle; the rest belongs to others. Singing pulls the
        model towards rare languages, so the sum over clips is what counts, not its first choice."""
        t, dec = torch(), self.net.lid_decoder
        f = t.from_numpy(kaldi_fbank(clip, self.path / "cmvn.ark"))[None].to(
            self.device, self.dtype
        )
        with t.inference_mode():
            enc, _ = self.net.encoder(f, t.tensor([f.shape[1]], device=self.device))
            y = dec.probabilities(enc, [dec.sos, self.index["zh"]]).cpu().numpy()
        finite(y, self.device, "firered-lid")
        lang, dialect = y
        out = {k: float(lang[self.index[k]]) for k in self.LANGS}
        zh = out["zh"]
        for code, name in (("yue", "yue"), ("nan", "min")):
            out[code] = zh * float(dialect[self.index[name]])
            out["zh"] -= out[code]
        return out


def detect_language(rt: Runtime, p: dict, ctx: Ctx) -> dict:
    """params: input, model?, device?, wait_vram_s?, tier?"""
    x = audio.load_mono(p["input"], SR)
    parts = phrases(activity(rt, x), max_ms=15000)
    if not parts:
        return {"lang": "other", "confidence": 0.0}
    mid = resolve("lid", p.get("model"), p.get("tier"))
    # Up to six long phrases spread over the song.
    parts = sorted(parts, key=lambda s: s[0] - s[1])[:12]
    parts = sorted(parts)[:: max(1, len(parts) // 6)][:6]
    clips = [x[a * SR // 1000 : b * SR // 1000] for a, b in parts]
    if mid == "firered-lid":

        def ask(net) -> list[tuple[str, float]]:
            out = []
            for i, c in enumerate(clips):
                ctx.check()
                out += [(lang, q * len(c)) for lang, q in net(c).items()]
                ctx.progress((i + 1) / len(clips))
            return out

        votes = on_device(rt, mid, p, ctx, lambda d: FireRedLid(mid, d), ask)[0]
    elif mid.startswith("qwen3-asr"):

        def hear(net) -> list:
            out = []
            for i, c in enumerate(clips):
                out += net([c], None, ctx)
                ctx.progress((i + 1) / len(clips))
            return out

        heard = on_asr(rt, mid, p, ctx, hear)
        votes = [(h.lang, h.confidence * len(c)) for h, c in zip(heard, clips)]
    else:
        raise InvalidInput(f"{mid} cannot detect languages")
    lang, share = vote(votes)
    sure = sum(w for _, w in votes) / max(1, sum(len(c) for c in clips))
    if sure < 0.05:
        lang = "other"
    return {"lang": lang, "confidence": round(share * min(1.0, sure), 3), "model": mid}
