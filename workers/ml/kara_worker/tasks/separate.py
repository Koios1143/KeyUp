"""Vocals / instrumental separation, then lead / backing.

Models run at 44.1 kHz. Outputs are 48 kHz and exactly as long as the input. The
instrumental is the original minus the estimated vocals, so the two always sum to
the original, phase included, and content above 22 kHz is kept.
"""

from __future__ import annotations

import logging
from pathlib import Path

import numpy as np

from .. import audio
from ..context import Ctx
from ..dsp import fit_length, resample, rms_db
from ..errors import GpuOutOfMemory, InvalidInput, ModelFailed
from ..manifest import installed, manifest, require, resolve
from ..runtime import Adaptive, Runtime, apply_weights, load_checkpoint, torch
from ..vad import voice_probability

log = logging.getLogger("kara.separate")
SR = 44100
STEMS = ("instrumental", "vocals", "lead", "backing")

_B = {  # frequency bins per band
    "xe": [2] * 24 + [4] * 36 + [12] * 16 + [24] * 8 + [48] * 4 + [128, 129],
    "std": [2] * 24 + [4] * 12 + [12] * 8 + [24] * 8 + [48] * 8 + [128, 129],
}
ARCH = {
    "bs-roformer-leap-xe": dict(file="Xe/bs_leap_xe_voc.ckpt", chunk=881559, net=dict(dim=256, depth=16, bands=_B["xe"], hop=512)),
    "bs-roformer-karaoke-anvuew": dict(file="karaoke_bs_roformer_anvuew.ckpt", chunk=640000, net=dict(dim=256, depth=12, bands=_B["std"], hop=512)),
    "mel-roformer-kim": dict(file="MelBandRoformer.ckpt", chunk=352800, net=dict(dim=384, depth=6, mel_bands=60, hop=441)),
}


class Separator:
    def __init__(self, model_id: str, device: str):
        from ..nets.roformer import BandRoformer

        a = ARCH[model_id]
        state = load_checkpoint(require(model_id) / a["file"])
        state = state.get("state_dict", state.get("state", state))
        net = BandRoformer(**a["net"])
        apply_weights(net, {k: v.float() for k, v in state.items()})
        self.id, self.device, self.chunk = model_id, device, a["chunk"]
        self.net = net.eval().to(device)

    def _run(self, x: np.ndarray, ctx: Ctx, lo: float, hi: float) -> np.ndarray:
        """One chunk, (2, n) in and out."""
        t = torch()
        cuda = self.device == "cuda"

        def step(i, n):
            if cuda:
                t.cuda.synchronize()  # otherwise the queue hides progress and delays cancellation
            ctx.progress(lo + (hi - lo) * i / n)

        with t.inference_mode():
            wav = t.from_numpy(x[None]).to(self.device)
            with t.autocast("cuda", dtype=t.float16, enabled=cuda):
                y = self.net(wav, step)
            if cuda and not bool(t.isfinite(y).all()):
                log.warning("half precision overflowed; repeating the chunk in full precision")
                y = self.net(wav, step)
            return y[0].float().cpu().numpy()

    def __call__(self, x: np.ndarray, ctx: Ctx) -> np.ndarray:
        """x: (2, n) at 44.1 kHz -> the model's target stem, same shape."""
        n = x.shape[1]
        sizes = [c for c in (self.chunk, 660000, 485000, 352800, 264600, 176400, 110250) if c <= self.chunk]
        while len(sizes) > 1 and sizes[1] >= 1.5 * n:  # no need to fill a long chunk with padding
            sizes.pop(0)
        ladder = Adaptive(sizes, self.id)
        out, weight = np.zeros_like(x), np.zeros(n, np.float32)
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
                    y = self._run(piece, ctx, max(pos + half, 0) / (n + half), min(pos + c, n + half) / (n + half))
                except Exception as e:
                    ladder.shrink(e)
                    Runtime.trim()
                    # Finished audio reaches pos + half of the old size; restart with overlap over it.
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


def _second_choice(rt: Runtime, used: str, mix: np.ndarray, vocals: np.ndarray) -> str | None:
    """Very old or narrow-band recordings can defeat a model completely: silence although the
    mix clearly holds a voice. Another installed model gets a try then."""
    if float(np.percentile(rms_db(vocals.mean(axis=0), SR, 50, 100), 95)) > -55:
        return None
    others = [m["id"] for m in manifest()["models"] if "separation" in m["tasks"] and m["id"] != used and m["id"] in ARCH and installed(m["id"])]
    voice = voice_probability(rt, resample(mix.mean(axis=0), SR, 16000)) if others else None
    return others[0] if voice is not None and float((voice > 0.6).mean()) > 0.2 else None


SPLIT_WAIT_S = 120.0


def _split(rt: Runtime, model_id: str, vocals: np.ndarray, p: dict, ctx: Ctx) -> np.ndarray | None:
    """The lead, or None. The song can be sung without it, so a failure here must not throw away
    the vocals and the instrumental. If another program took the memory, it gets a little time."""
    for wait in (p.get("wait_vram_s"), SPLIT_WAIT_S):
        try:
            device = rt.device(model_id, {**p, "wait_vram_s": wait}, ctx)
            return rt.get(model_id, device, lambda d: Separator(model_id, d), ctx)(vocals, ctx)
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
        if i not in ARCH:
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

    device = rt.device(vocal_id, p, ctx)
    net = rt.get(vocal_id, device, lambda d: Separator(vocal_id, d), ctx)
    vocals44 = net(x, ctx.sub(0.03, 0.6 if split else 0.93))
    if other := _second_choice(rt, vocal_id, x, vocals44):
        log.info("%s found no vocals; trying %s", vocal_id, other)
        vocal_id = other
        device = rt.device(other, p, ctx)
        vocals44 = rt.get(other, device, lambda d: Separator(other, d), ctx)(x, ctx.sub(0.6, 0.63) if split else ctx.sub(0.93, 0.95))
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
    lead44 = _split(rt, split_id, vocals44, p, ctx.sub(0.63, 0.96)) if split else None
    if lead44 is not None:
        lead = fit_length(resample(lead44, SR, audio.OUT_SR), n)
        if no_lead(vocals, lead):
            log.info("the voice was taken for backing: lead is the whole vocal track")
            lead, whole = vocals, True
        save("lead", lambda: lead)
        save("backing", lambda: vocals - lead)
    ctx.progress(1.0)
    return {"files": files, "no_lead": whole, "sample_rate": audio.OUT_SR, "samples": n, "model": vocal_id, "karaoke_model": split_id if lead44 is not None else None, "device": device}
