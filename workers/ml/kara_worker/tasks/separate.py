"""Vocals / instrumental separation, then lead / backing.

Models run at 44.1 kHz. Outputs are 48 kHz and exactly as long as the input. The
instrumental is the original minus the estimated vocals, so the two always sum to
the original, phase included, and content above 22 kHz is kept.
"""

from __future__ import annotations

import logging
import os
from pathlib import Path

import numpy as np

from .. import audio
from ..context import Ctx
from ..dsp import fit_length, resample, rms_db
from ..errors import GpuOutOfMemory, InvalidInput, ModelFailed
from ..manifest import installed, manifest, require, resolve
from ..runtime import (
    Adaptive,
    Runtime,
    apply_weights,
    finite,
    load_checkpoint,
    on_device,
    torch,
)
from ..vad import voice_probability

log = logging.getLogger("kara.separate")
SR = 44100
STEMS = ("instrumental", "vocals", "lead", "backing")

_B = {  # frequency bins per band
    "xe": [2] * 24 + [4] * 36 + [12] * 16 + [24] * 8 + [48] * 4 + [128, 129],
    "std": [2] * 24 + [4] * 12 + [12] * 8 + [24] * 8 + [48] * 8 + [128, 129],
}
ARCH = {
    "bs-roformer-leap-xe": dict(
        file="Xe/bs_leap_xe_voc.ckpt",
        chunk=881559,
        net=dict(dim=256, depth=16, bands=_B["xe"], hop=512),
    ),
    "bs-roformer-karaoke-anvuew": dict(
        file="karaoke_bs_roformer_anvuew.ckpt",
        chunk=640000,
        net=dict(dim=256, depth=12, bands=_B["std"], hop=512),
    ),
    "bs-roformer-duet-sucial": dict(
        file="model_chorus_bs_roformer_ep_267_sdr_24.1275.ckpt",
        chunk=352800,
        net=dict(dim=384, depth=8, bands=_B["std"], hop=441, stems=2),
    ),
    "melband-roformer-duet": dict(
        file="model_mel_band_roformer_ep_0_sdr_7.9319_fixed.ckpt",
        chunk=352800,
        net=dict(dim=384, depth=6, mel_bands=60, mask_expansion=2, hop=441, stems=2),
    ),
    "mel-roformer-kim": dict(
        file="MelBandRoformer.ckpt", chunk=352800, net=dict(dim=384, depth=6, mel_bands=60, hop=441)
    ),
}


class Separator:
    def __init__(self, model_id: str, device: str):
        from ..nets.roformer import BandRoformer

        a = ARCH[model_id]
        state = load_checkpoint(require(model_id) / a["file"])
        state = state.get("state_dict", state.get("state", state))
        net = BandRoformer(**a["net"])
        apply_weights(net, {k: v.float() for k, v in state.items()})
        self.id, self.device, self.chunk, self.stems = (
            model_id,
            device,
            a["chunk"],
            len(net.mask_estimators),
        )
        self.net = net.eval().to(device)

    def _run(self, x: np.ndarray, ctx: Ctx, lo: float, hi: float) -> np.ndarray:
        """One chunk, (2, n) in and out."""
        t = torch()
        cuda = self.device == "cuda"

        def step(i, n):
            if self.device != "cpu":
                # otherwise the queue hides progress and delays cancellation
                (t.cuda if cuda else t.mps).synchronize()
            ctx.progress(lo + (hi - lo) * i / n)

        with t.inference_mode():
            wav = t.from_numpy(x[None]).to(self.device)
            with t.autocast("cuda", dtype=t.float16, enabled=cuda):
                y = self.net(wav, step)
            if cuda and not bool(t.isfinite(y).all()):
                log.warning("half precision overflowed; repeating the chunk in full precision")
                y = self.net(wav, step)
            y = y[0].float().cpu().numpy()
        if self.device == "mps":  # in full precision, so there is nothing to repeat here
            finite(y, self.device, self.id)
            # Commands that the driver dropped leave zeros or old memory behind.
            peak, most = float(np.abs(x).max()), float(np.abs(y).max())
            if (peak > 1e-3 and most == 0) or most > 10 * max(peak, 1e-3):
                raise ModelFailed(f"{self.id}: peak {most:.3g} from audio with {peak:.3g}")
        return y

    def __call__(self, x: np.ndarray, ctx: Ctx) -> np.ndarray:
        """x: (2, n) at 44.1 kHz -> the model's target stem, same shape. Several stems share the channels."""
        n = x.shape[1]
        sizes = [
            c
            for c in (self.chunk, 660000, 485000, 352800, 264600, 176400, 110250)
            if c <= self.chunk
        ]
        while len(sizes) > 1 and sizes[1] >= 1.5 * n:  # no need to fill a long chunk with padding
            sizes.pop(0)
        ladder = Adaptive(sizes, self.id)
        out, weight = np.zeros((2 * self.stems, n), x.dtype), np.zeros(n, np.float32)
        pos = -(ladder.size // 2)  # start of the next chunk; the edges are mirrored
        while pos < n:
            c = ladder.size
            half = c // 2
            a, b = max(pos, 0), min(pos + c, n)
            piece = x[:, a:b]
            if np.abs(piece).max() > 1e-5:
                pad = (a - pos, pos + c - b)
                piece = np.pad(piece, ((0, 0), pad), mode="reflect" if b - a > 1 else "edge")
                try:
                    y = self._run(
                        piece,
                        ctx,
                        max(pos + half, 0) / (n + half),
                        min(pos + c, n + half) / (n + half),
                    )
                except Exception as e:
                    ladder.shrink(e)
                    Runtime.trim()
                    # Finished audio reaches pos + half of the old size; restart with overlap over
                    # it.
                    pos = max(pos + half - ladder.size // 2, -(ladder.size // 2))
                    continue
                win = np.sin(np.pi * (np.arange(c, dtype=np.float32) + 0.5) / c) ** 2 + 1e-6
                out[:, a:b] += y[:, pad[0] : pad[0] + b - a] * win[pad[0] : pad[0] + b - a]
            else:
                win = np.sin(np.pi * (np.arange(c, dtype=np.float32) + 0.5) / c) ** 2 + 1e-6
            weight[a:b] += win[a - pos : b - pos]
            pos += half
        ctx.progress(1.0)
        return out / np.maximum(weight, 1e-9)


class Demucs:
    """HT-Demucs with ONNX Runtime: several times as fast as the RoFormers, with more of the
    instruments left in the voice. The file is the vocals expert of the fine-tuned set."""

    CHUNK, VOCALS = 343980, 3
    LIMIT_MB = 3072

    def __init__(self, model_id: str, device: str):
        torch()  # brings the CUDA libraries that ONNX Runtime needs
        import onnxruntime as ort

        o = ort.SessionOptions()
        o.log_severity_level = 3
        o.intra_op_num_threads = max(1, (os.cpu_count() or 4) // 2)
        cuda = (
            "CUDAExecutionProvider",
            {
                "arena_extend_strategy": "kSameAsRequested",
                "gpu_mem_limit": self.LIMIT_MB << 20,
                "cudnn_conv_algo_search": "HEURISTIC",
            },
        )
        self.net = ort.InferenceSession(
            str(require(model_id) / "model.onnx"),
            o,
            providers=[cuda, "CPUExecutionProvider"]
            if device == "cuda"
            else ["CPUExecutionProvider"],
        )
        self.id, self.device = model_id, device
        if device == "cuda" and self.net.get_providers()[0] != cuda[0]:
            log.warning("ONNX Runtime cannot use the GPU; separation runs on the CPU")

    def __call__(self, x: np.ndarray, ctx: Ctx) -> np.ndarray:
        """x: (2, n) at 44.1 kHz -> the vocals, same shape."""
        n, c = x.shape[1], self.CHUNK
        out, weight = np.zeros_like(x), np.zeros(n, np.float32)
        win = np.minimum(np.arange(1, c + 1), np.arange(c, 0, -1)).astype(np.float32)
        starts = range(0, max(n - c // 4, 1), c * 3 // 4)
        for i, a in enumerate(starts):
            ctx.progress(i / len(starts))
            piece = x[:, a : a + c]
            m = piece.shape[1]
            if (
                np.abs(piece).max(initial=0) > 1e-5
            ):  # it divides by the level, which silence does not have
                y = self.net.run(
                    None, {"mix": np.pad(piece, ((0, 0), (0, c - m)))[None].astype(np.float32)}
                )[0][0, self.VOCALS]
                if not np.isfinite(y).all():
                    raise ModelFailed("separation produced invalid samples")
                out[:, a : a + m] += y[:, :m] * win[:m]
            weight[a : a + m] += win[:m]
        ctx.progress(1.0)
        return out / np.maximum(weight, 1e-9)


DEMUCS = "htdemucs-ft-vocals"
SEPARATORS = {**dict.fromkeys(ARCH, Separator), DEMUCS: Demucs}


def _separator(model_id: str, device: str):
    return SEPARATORS[model_id](model_id, device)


def on_separator(rt: Runtime, model_id: str, p: dict, ctx: Ctx, work) -> tuple:
    """`on_device` for a separation model."""
    return on_device(rt, model_id, p, ctx, lambda d: _separator(model_id, d), work)


def _second_choice(rt: Runtime, used: str, mix: np.ndarray, vocals: np.ndarray) -> str | None:
    """Very old or narrow-band recordings can defeat a model completely: silence although the
    mix clearly holds a voice. Another installed model gets a try then."""
    if float(np.percentile(rms_db(vocals.mean(axis=0), SR, 50, 100), 95)) > -55:
        return None
    others = [
        m["id"]
        for m in manifest()["models"]
        if "separation" in m["tasks"]
        and m["id"] != used
        and m["id"] in SEPARATORS
        and installed(m["id"])
    ]
    voice = voice_probability(rt, resample(mix.mean(axis=0), SR, 16000)) if others else None
    voice = None if voice is None else voice.max(axis=1)
    return others[0] if voice is not None and float((voice > 0.6).mean()) > 0.2 else None


SPLIT_WAIT_S = 120.0

# With rough vocals the karaoke model takes parts of the lead for backing. Some of the
# instruments in its input prevent that; `_within` then removes them from the lead.
HINT = {DEMUCS: 0.5}


def _within(vocals: np.ndarray, lead: np.ndarray) -> np.ndarray:
    """The vocals, in each time and frequency at most as loud as `lead`."""
    t = torch()
    win = t.hann_window(2048)
    v, l = (
        t.stft(t.from_numpy(x), 2048, 512, window=win, return_complex=True) for x in (vocals, lead)
    )
    return t.istft(
        v * (l.abs() / (v.abs() + 1e-8)).clamp(max=1), 2048, 512, window=win, length=vocals.shape[1]
    ).numpy()


def _split(rt: Runtime, model_id: str, vocals: np.ndarray, p: dict, ctx: Ctx) -> np.ndarray | None:
    """The lead, or None. The song can be sung without it, so a failure here must not throw away
    the vocals and the instrumental. If another program took the memory, it gets a little time."""
    for wait in (p.get("wait_vram_s"), SPLIT_WAIT_S):
        try:
            return on_separator(
                rt, model_id, {**p, "wait_vram_s": wait}, ctx, lambda net: net(vocals, ctx)
            )[0]
        except GpuOutOfMemory as e:
            log.warning("lead and backing: %s", e)
            rt.unload()
        except ModelFailed as e:
            log.warning("lead and backing stay together: %s", e)
            return None
    return None


def no_lead(vocals: np.ndarray, lead: np.ndarray) -> bool:
    """Choirs, and some solo singers, end up in "backing" as a whole. The lead must sound during
    at least half of the sung time to be worth using."""
    v, l = (rms_db(x.mean(axis=0), audio.OUT_SR, 50, 100) for x in (vocals, lead))
    sung = v > max(-55.0, float(np.percentile(v, 95)) - 25)
    return bool(sung.any()) and float((l[sung] > v[sung] - 15).mean()) < 0.5


def separate(rt: Runtime, p: dict, ctx: Ctx) -> dict:
    """params: input, out_dir, model?, karaoke_model?, stems?, device?, wait_vram_s?

    Without karaoke_model, lead and backing are returned as null. `no_lead` in the result
    means that the lead stem is the whole vocal track and backing is silent.
    """
    stems = p.get("stems") or list(STEMS)
    if bad := set(stems) - set(STEMS):
        raise InvalidInput(f"unknown stems: {sorted(bad)}")
    vocal_id = resolve("separation", p.get("model"), p.get("tier") or "max")
    split_id = p.get("karaoke_model")
    if split_id:
        split_id = resolve("separation.karaoke", split_id, p.get("tier") or "max")
    for i in filter(None, (vocal_id, split_id)):
        if i not in SEPARATORS:
            raise InvalidInput(f"{i} is not a separation model")
    split = bool(split_id) and bool({"lead", "backing"} & set(stems))
    out_dir = Path(p["out_dir"])
    out_dir.mkdir(parents=True, exist_ok=True)

    x, sr = audio.read(p["input"])
    n = -(-x.shape[1] * audio.OUT_SR // sr)
    x = audio.stereo(x)
    mix = fit_length(resample(x, sr, audio.OUT_SR), n)
    x = resample(x, sr, SR)
    ctx.progress(0.02)

    sub = ctx.sub(0.03, 0.6 if split else 0.93)
    vocals44, device = on_separator(rt, vocal_id, p, ctx, lambda net: net(x, sub))
    if other := _second_choice(rt, vocal_id, x, vocals44):
        log.info("%s found no vocals; trying %s", vocal_id, other)
        vocal_id = other
        sub = ctx.sub(0.6, 0.63) if split else ctx.sub(0.93, 0.95)
        vocals44, device = on_separator(rt, other, p, ctx, lambda net: net(x, sub))
    vocals = fit_length(resample(vocals44, SR, audio.OUT_SR), n)
    files: dict[str, str | None] = dict.fromkeys(stems)
    whole = False

    def save(name: str, make) -> None:
        if name in stems:
            ctx.check()
            path = out_dir / f"{name}.flac"
            audio.write_flac(path, make())
            files[name] = str(path)

    save("instrumental", lambda: mix - vocals)
    save("vocals", lambda: vocals)
    lead44 = None
    if split:
        hint = HINT.get(vocal_id, 0.0) if vocals44.shape[1] >= 2048 else 0.0
        lead44 = _split(
            rt,
            split_id,
            vocals44 + hint * (x - vocals44) if hint else vocals44,
            p,
            ctx.sub(0.63, 0.96),
        )
        if hint and lead44 is not None:
            lead44 = _within(vocals44, lead44)
    if lead44 is not None:
        lead = fit_length(resample(lead44, SR, audio.OUT_SR), n)
        if no_lead(vocals, lead):
            log.info("the voice was taken for backing: lead is the whole vocal track")
            lead, whole = vocals, True
        save("lead", lambda: lead)
        save("backing", lambda: vocals - lead)
    ctx.progress(1.0)
    return {
        "files": files,
        "no_lead": whole,
        "sample_rate": audio.OUT_SR,
        "samples": n,
        "model": vocal_id,
        "karaoke_model": split_id if lead44 is not None else None,
        "device": device,
    }
