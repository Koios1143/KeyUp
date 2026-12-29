"""Speech recognisers behind one interface: a batch of clips in, text out."""

from __future__ import annotations

import re
import logging
from dataclasses import dataclass, field

import numpy as np

from .. import ctc, text
from ..context import Ctx
from ..errors import InvalidInput
from ..manifest import entry, require
from ..runtime import (
    Runtime,
    apply_weights,
    finite,
    half,
    hf,
    load_checkpoint,
    on_device,
    torch,
)
from ..vad import kaldi_fbank

log = logging.getLogger("kara.asr")
SR = 16000


@dataclass
class Heard:
    text: str
    confidence: float
    lang: str | None = None
    cut: bool = False  # stopped at the length limit, usually a repetition loop
    spans: list[tuple[int, int, float]] = field(
        default_factory=list
    )  # ms and confidence per text.tokenize() token


class _Watch:
    """Stops generation on cancellation and records how sure each step was."""

    def __init__(self, ctx: Ctx, prompt: int):
        tf = hf()
        t, watch = torch(), self
        self.probs: list = []

        class Stop(tf.StoppingCriteria):
            def __call__(self, ids, scores, **kw):
                return t.full(
                    (ids.shape[0],), ctx.cancel_event.is_set(), dtype=t.bool, device=ids.device
                )

        class Record(tf.LogitsProcessor):
            def __call__(self, ids, scores):
                watch.probs.append(scores.float().softmax(-1).amax(-1))
                return scores

        self.kwargs = dict(
            stopping_criteria=tf.StoppingCriteriaList([Stop()]),
            logits_processor=tf.LogitsProcessorList([Record()]),
            do_sample=False,
            num_beams=1,
        )

    def confidence(self, lengths: list[int]) -> list[float]:
        if not self.probs:
            return [0.0] * len(lengths)
        p = torch().stack(self.probs, 1).cpu().numpy()
        return [float(p[i, : max(1, n)].mean()) for i, n in enumerate(lengths)]


def _lengths(ids, stops: set[int]) -> tuple[list[int], list[bool]]:
    n, cut = [], []
    for row in ids.tolist():
        k = next((i for i, v in enumerate(row) if v in stops), len(row))
        n.append(k)
        cut.append(k == len(row))
    return n, cut


def _stops(model, tok) -> set[int]:
    e = model.generation_config.eos_token_id
    return {
        i
        for i in ([e] if isinstance(e, int) else list(e or []))
        + [tok.eos_token_id, tok.pad_token_id]
        if i is not None
    }


def _tidy(net):
    """Lengths are set per call; the stored limit would only cause warnings."""
    net.generation_config.max_length = None
    return net


def _limit(clips: list[np.ndarray], per_s: float) -> int:
    return int(24 + per_s * max(len(c) for c in clips) / SR)


class Qwen:
    LANG = {
        "zh": "Chinese",
        "yue": "Cantonese",
        "ja": "Japanese",
        "ko": "Korean",
        "en": "English",
        "nan": "Chinese",
    }
    BATCH = [8, 4, 2, 1]

    def __init__(self, model_id: str, device: str):
        tf = hf()

        path = str(require(model_id))
        self.device, self.dtype = device, half(device)
        self.proc = tf.AutoProcessor.from_pretrained(path, local_files_only=True)
        self.net = _tidy(
            tf.Qwen3ASRForConditionalGeneration.from_pretrained(
                path, dtype=self.dtype, local_files_only=True
            )
            .eval()
            .to(device)
        )
        self.stops = _stops(self.net, self.proc.tokenizer)

    def __call__(self, clips, lang, ctx) -> list[Heard]:
        inp = self.proc.apply_transcription_request(
            audio=list(clips), language=self.LANG.get(lang)
        ).to(self.device, self.dtype)
        w = _Watch(ctx, inp["input_ids"].shape[1])
        with torch().inference_mode():
            ids = self.net.generate(**inp, max_new_tokens=_limit(clips, 12), **w.kwargs)[
                :, inp["input_ids"].shape[1] :
            ]
        ctx.check()
        n, cut = _lengths(ids, self.stops)
        out = []
        for d, c, k in zip(self.proc.decode(ids, return_format="parsed"), w.confidence(n), cut):
            d = d if isinstance(d, dict) else {"transcription": str(d), "language": None}
            said = d.get("transcription") or ""
            out.append(Heard(said, c, lang or written_in(said, _code(d.get("language"))), k))
        return out


_NAMES = {
    "chinese": "zh",
    "mandarin": "zh",
    "cantonese": "yue",
    "japanese": "ja",
    "korean": "ko",
    "english": "en",
    "minnan": "nan",
    "hokkien": "nan",
}


def _code(name) -> str | None:
    if not name:
        return None
    n = str(name).lower().strip().split(",")[0]
    return _NAMES.get(n) or (n if n in ("zh", "yue", "ja", "ko", "en", "nan") else "other")


def written_in(s: str, label: str | None) -> str | None:
    """Language of a transcript from its script. Qwen3-ASR labels Japanese and Korean singing
    "English" while it writes kana or hangul, so the script counts for more than the label."""
    kana, hangul, han, latin = (
        len(re.findall(p, s))
        for p in (r"[\u3041-\u30fa]", r"[\uac00-\ud7a3]", r"[\u3400-\u9fff]", r"[A-Za-z]+")
    )
    if hangul > max(kana, han) and hangul >= latin:
        return "ko"
    if kana and kana + han >= latin and (kana >= 0.1 * (kana + han)):
        return "ja"
    if han > latin:
        return label if label in ("zh", "yue", "nan") else "zh"
    return label


class Cohere:
    """The model also has a word timing head, but on singing it is far off, so it is not used."""

    LANGS = {"ar", "de", "el", "en", "es", "fr", "it", "ja", "ko", "nl", "pl", "pt", "vi", "zh"}
    BATCH = [8, 4, 2, 1]

    def __init__(self, model_id: str, device: str):
        tf = hf()

        path = str(require(model_id))
        self.device, self.dtype = device, half(device)
        self.proc = tf.AutoProcessor.from_pretrained(path, local_files_only=True)
        self.net = _tidy(
            tf.AutoModelForSpeechSeq2Seq.from_pretrained(
                path, dtype=self.dtype, local_files_only=True
            )
            .eval()
            .to(device)
        )
        self.stops = _stops(self.net, self.proc.tokenizer)

    def __call__(self, clips, lang, ctx) -> list[Heard]:
        inp = self.proc.apply_transcription_request(
            list(clips), language=lang if lang in self.LANGS else None
        ).to(self.device, self.dtype)
        inp.pop("audio_chunk_index", None)  # clips are shorter than the model's window
        skip = inp["decoder_input_ids"].shape[1]
        w = _Watch(ctx, skip)
        with torch().inference_mode():
            ids = self.net.generate(**inp, max_new_tokens=_limit(clips, 14), **w.kwargs)[:, skip:]
        ctx.check()
        n, cut = _lengths(ids, self.stops)
        texts = [
            self.proc.tokenizer.decode(row[:k], skip_special_tokens=True).strip()
            for row, k in zip(ids, n)
        ]
        return [Heard(s, c, lang, k) for s, c, k in zip(texts, w.confidence(n), cut)]


def _spans(
    logp: np.ndarray, words: list[list[int]], blank: int, hop: int, shift: int, ctx: Ctx
) -> list[tuple[int, int, float]]:
    """Times of each word from a recogniser's own CTC head; empty when they cannot be aligned."""
    labels = [k for ids in words for k in (ids or [ctc.STAR])]
    if not labels:
        return []
    s = ctc.align(ctc.extend(logp, blank), labels, blank, check=ctx.check)
    if s is None:
        return []
    out, k = [], 0
    for ids in words:
        m = k + max(1, len(ids)) - 1
        out.append(
            (
                max(0, int(s.start[k]) * hop + shift),
                max(0, int(s.end[m]) * hop + shift),
                float(np.exp(np.maximum(s.score[k : m + 1], -12).mean())),
            )
        )
        k = m + 1
    return out


class FireRed:
    BATCH = [6, 3, 1]

    def __init__(self, model_id: str, device: str):
        from ..nets.firered import FireRedAed

        path = require(model_id)
        self.path, self.device, self.dtype = (
            path,
            device,
            half(device),
        )
        ck = load_checkpoint(path / "model.pth.tar")
        net = FireRedAed(ck["args"])
        apply_weights(net, ck["model_state_dict"], ("encoder.positional", "decoder.positional"))
        self.net = net.eval().to(device, self.dtype)
        self.ids = [
            line.rsplit(None, 1)[0]
            for line in (path / "dict.txt").read_text("utf-8").splitlines()
            if line.strip()
        ]
        self.index = {s: i for i, s in enumerate(self.ids)}

    def __call__(self, clips, lang, ctx) -> list[Heard]:
        t = torch()
        f = [kaldi_fbank(c, self.path / "cmvn.ark") for c in clips]
        size = t.tensor([len(a) for a in f])
        x = t.zeros(len(f), int(size.max()), 80)
        for i, a in enumerate(f):
            x[i, : len(a)] = t.from_numpy(a)
        with t.inference_mode():
            enc, mask = self.net.encoder(x.to(self.device, self.dtype), size.to(self.device))
            logp = self.net.ctc(enc).cpu().numpy()
            hyps = self.net.decoder.beam_search(
                enc, mask[:, 0] if mask.dim() == 3 else mask, 3, _limit(clips, 9), on_step=ctx.check
            )
        frames = mask.reshape(len(f), -1).sum(-1).tolist()
        out = []
        for i, (ids, probs) in enumerate(hyps):
            s = (
                "".join(self.ids[k] for k in ids if not self.ids[k].startswith("<"))
                .replace("▁", " ")
                .strip()
                .lower()
            )
            h = Heard(
                s, float(np.mean(probs)) if probs else 0.0, lang, len(ids) >= _limit(clips, 9) - 1
            )
            h.spans = self._times(s, ids, logp[i, : int(frames[i])], ctx)
            out.append(h)
        return out

    def _times(
        self, s: str, ids: list[int], logp: np.ndarray, ctx: Ctx
    ) -> list[tuple[int, int, float]]:
        toks, pieces, flat = text.tokenize(s), [], []
        for k in ids:  # characters of the text covered by each piece
            p = self.ids[k]
            if not p.startswith("<"):
                flat += [(k, c.lower()) for c in p.replace("▁", "")]
        pos = 0
        for w, _, _ in toks:
            got = []
            for c in w:
                while pos < len(flat) and flat[pos][1] != c:
                    pos += 1
                if pos < len(flat):
                    if not got or got[-1][1] != pos - 1 or got[-1][0] != flat[pos][0]:
                        got.append([flat[pos][0], pos])
                    else:
                        got[-1][1] = pos
                    pos += 1
            pieces.append([g[0] for g in got])
        return _spans(logp, pieces, 0, 40, -60, ctx)


class Whisper:
    LANG = {"zh": "zh", "nan": "zh", "yue": "yue", "ja": "ja", "ko": "ko", "en": "en"}
    BATCH = [8, 4, 2, 1]

    def __init__(self, model_id: str, device: str):
        tf = hf()

        path = str(require(model_id))
        self.device, self.dtype = device, torch().float32 if device == "cpu" else torch().float16
        self.proc = tf.WhisperProcessor.from_pretrained(path, local_files_only=True)
        self.net = _tidy(
            tf.WhisperForConditionalGeneration.from_pretrained(
                path, dtype=self.dtype, local_files_only=True
            )
            .eval()
            .to(device)
        )
        self.stops = _stops(self.net, self.proc.tokenizer)

    def __call__(self, clips, lang, ctx) -> list[Heard]:
        f = self.proc.feature_extractor(
            list(clips), sampling_rate=SR, return_tensors="pt", return_attention_mask=True
        )
        w = _Watch(ctx, 0)
        with torch().inference_mode():
            ids = self.net.generate(
                input_features=f["input_features"].to(self.device, self.dtype),
                attention_mask=f["attention_mask"].to(self.device),
                language=self.LANG.get(lang),
                task="transcribe",
                return_timestamps=False,
                max_new_tokens=min(440, _limit(clips, 14)),
                **w.kwargs,
            )
        ctx.check()
        n, cut = _lengths(ids[:, 4:], self.stops)
        texts = self.proc.batch_decode(ids, skip_special_tokens=True)
        code = (
            [self.proc.tokenizer.decode([row[1]]).strip("<|>") for row in ids.tolist()]
            if lang not in self.LANG
            else [lang] * len(texts)
        )
        return [
            Heard(s.strip(), c, lang or (_code(l) if l in self.LANG else "other"), k)
            for s, c, l, k in zip(texts, w.confidence(n), code, cut)
        ]


KINDS = {
    "qwen3-asr-1.7b": Qwen,
    "qwen3-asr-0.6b": Qwen,
    "cohere-transcribe-2": Cohere,
    "cohere-transcribe-2-nano": Cohere,
    "firered-asr2-aed": FireRed,
    "whisper-large-v3": Whisper,
}


def on_asr(rt: Runtime, model_id: str, params: dict, ctx: Ctx, work, check=None):
    """The result of `work(recogniser)`, see `on_device`."""
    if model_id not in KINDS:
        raise InvalidInput(f"{model_id} is not a speech recogniser")
    require(model_id)

    def careful(net):
        out = work(net)
        finite([h.confidence for h in out], net.device, model_id)
        return out

    load = lambda d: KINDS[model_id](model_id, d)
    return on_device(rt, model_id, params, ctx, load, careful, check)[0]


def family(model_id: str) -> str:
    return entry(model_id)["family"]
