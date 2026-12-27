"""Band-split RoFormer networks, inference only.

Derived from lucidrains/BS-RoFormer (MIT, (c) 2023 Phil Wang) and the variant in
ZFTurbo/Music-Source-Separation-Training (MIT, (c) 2024 Roman Solovyev), reduced to
what inference needs and freed of their dependencies. Parameter names match the
published checkpoints. The attention blocks are shared with beat_this.py.
"""

from __future__ import annotations

import torch
import torch.nn.functional as F
from torch import nn

from ..dsp import mel_filterbank


class Rotary(nn.Module):
    def __init__(self, dim: int):
        super().__init__()
        self.freqs = nn.Parameter(
            1.0 / (10000 ** (torch.arange(0, dim, 2).float() / dim)), requires_grad=False
        )

    def table(self, n: int, dtype) -> tuple[torch.Tensor, torch.Tensor]:
        a = torch.outer(
            torch.arange(n, device=self.freqs.device, dtype=torch.float32), self.freqs.float()
        )
        a = a.repeat_interleave(2, dim=-1)
        return a.cos().to(dtype), a.sin().to(dtype)


def rotate(x: torch.Tensor, cos: torch.Tensor, sin: torch.Tensor) -> torch.Tensor:
    half = torch.stack((-x[..., 1::2], x[..., ::2]), dim=-1).flatten(-2)
    return x * cos + half * sin


class RMSNorm(nn.Module):
    def __init__(self, dim: int):
        super().__init__()
        self.scale = dim**0.5
        self.gamma = nn.Parameter(torch.ones(dim))

    def forward(self, x):
        return F.normalize(x, dim=-1) * self.scale * self.gamma


class FeedForward(nn.Module):
    def __init__(self, dim: int, mult: int = 4):
        super().__init__()
        self.net = nn.Sequential(
            RMSNorm(dim),
            nn.Linear(dim, dim * mult),
            nn.GELU(),
            nn.Identity(),
            nn.Linear(dim * mult, dim),
            nn.Identity(),
        )

    def forward(self, x):
        return self.net(x)


class Attention(nn.Module):
    def __init__(self, dim: int, heads: int, dim_head: int, rotary_embed: Rotary):
        super().__init__()
        self.heads = heads
        self.rotary_embed = rotary_embed
        self.norm = RMSNorm(dim)
        self.to_qkv = nn.Linear(dim, heads * dim_head * 3, bias=False)
        self.to_gates = nn.Linear(dim, heads)
        self.to_out = nn.Sequential(nn.Linear(heads * dim_head, dim, bias=False), nn.Identity())

    def forward(self, x):
        x = self.norm(x)
        b, n, _ = x.shape
        q, k, v = self.to_qkv(x).view(b, n, 3, self.heads, -1).permute(2, 0, 3, 1, 4)
        cos, sin = self.rotary_embed.table(n, q.dtype)
        out = F.scaled_dot_product_attention(
            rotate(q, cos, sin), rotate(k, cos, sin), v.contiguous()
        )
        out = out * self.to_gates(x).permute(0, 2, 1).unsqueeze(-1).sigmoid()
        return self.to_out(out.transpose(1, 2).reshape(b, n, -1))


class Transformer(nn.Module):
    def __init__(
        self,
        dim: int,
        depth: int,
        heads: int,
        dim_head: int,
        rotary_embed: Rotary,
        norm_output: bool,
    ):
        super().__init__()
        self.layers = nn.ModuleList(
            nn.ModuleList([Attention(dim, heads, dim_head, rotary_embed), FeedForward(dim)])
            for _ in range(depth)
        )
        self.norm = RMSNorm(dim) if norm_output else nn.Identity()

    def forward(self, x):
        for attn, ff in self.layers:
            x = attn(x) + x
            x = ff(x) + x
        return self.norm(x)


class BandSplit(nn.Module):
    def __init__(self, dim: int, sizes: list[int]):
        super().__init__()
        self.sizes = sizes
        self.to_features = nn.ModuleList(
            nn.Sequential(RMSNorm(n), nn.Linear(n, dim)) for n in sizes
        )

    def forward(self, x):
        return torch.stack(
            [f(p) for p, f in zip(x.split(self.sizes, dim=-1), self.to_features)], dim=-2
        )


class MaskEstimator(nn.Module):
    def __init__(self, dim: int, sizes: list[int], depth: int, expansion: int = 4):
        super().__init__()
        hidden = dim * expansion
        self.to_freqs = nn.ModuleList()
        for n in sizes:
            dims = [dim, *[hidden] * (depth - 1), n * 2]
            mlp: list[nn.Module] = []
            for i, (a, b) in enumerate(zip(dims[:-1], dims[1:])):
                mlp.append(nn.Linear(a, b))
                if i < depth - 1:
                    mlp.append(nn.Tanh())
            self.to_freqs.append(nn.Sequential(nn.Sequential(*mlp), nn.GLU(dim=-1)))

    def forward(self, x):
        return torch.cat([f(p) for p, f in zip(x.unbind(dim=-2), self.to_freqs)], dim=-1)


class BandRoformer(nn.Module):
    """Stereo in, stereo stems out, one after another in the channels. `mel_bands` selects the Mel-Band variant."""

    def __init__(
        self,
        dim: int,
        depth: int,
        *,
        bands: list[int] | None = None,
        mel_bands: int = 0,
        hop: int = 512,
        heads: int = 8,
        dim_head: int = 64,
        mask_depth: int = 2,
        mask_expansion: int = 4,
        n_fft: int = 2048,
        stems: int = 1,
    ):
        super().__init__()
        self.n_fft, self.hop = n_fft, hop
        t_rot, f_rot = Rotary(dim_head), Rotary(dim_head)
        mel = mel_bands > 0
        self.layers = nn.ModuleList(
            nn.ModuleList(
                [
                    Transformer(dim, 1, heads, dim_head, t_rot, mel),
                    Transformer(dim, 1, heads, dim_head, f_rot, mel),
                ]
            )
            for _ in range(depth)
        )
        self.final_norm = nn.Identity() if mel else RMSNorm(dim)
        self.mel = mel
        if mel:
            bank = torch.from_numpy(mel_filterbank(44100, n_fft, mel_bands))
            bank[0][0] = 1.0
            bank[-1, -1] = 1.0
            used = bank > 0
            idx = torch.arange(used.shape[1]).expand(mel_bands, -1)[used]
            idx = (idx[:, None] * 2 + torch.arange(2)).flatten()
            self.register_buffer("freq_indices", idx, persistent=False)
            self.register_buffer(
                "bands_per_freq", used.sum(0).repeat_interleave(2).float(), persistent=False
            )
            bands = used.sum(1).tolist()
        else:
            assert bands and sum(bands) == n_fft // 2 + 1
        sizes = [4 * b for b in bands]  # complex x stereo
        self.band_split = BandSplit(dim, sizes)
        self.mask_estimators = nn.ModuleList(
            MaskEstimator(dim, sizes, mask_depth + mel, mask_expansion) for _ in range(stems)
        )
        self.register_buffer("window", torch.hann_window(n_fft), persistent=False)

    def forward(self, audio: torch.Tensor, step=None) -> torch.Tensor:
        """audio: (b, 2, t) float32 -> (b, 2 * stems, t). `step(i, n)` is called after each block and may raise to abort."""
        b, s, length = audio.shape
        spec = torch.stft(
            audio.reshape(b * s, length),
            self.n_fft,
            self.hop,
            window=self.window,
            return_complex=True,
        )
        f, t = spec.shape[-2:]
        spec = (
            spec.view(b, s, f, t).transpose(1, 2).reshape(b, f * s, t)
        )  # frequencies with left/right interleaved
        x = torch.view_as_real(spec[:, self.freq_indices] if self.mel else spec)
        x = self.band_split(x.permute(0, 2, 1, 3).reshape(b, t, -1))  # b t bands d
        n = len(self.layers)
        for i, (time_tr, freq_tr) in enumerate(self.layers):
            _, _, k, d = x.shape
            x = time_tr(x.transpose(1, 2).reshape(b * k, t, d)).view(b, k, t, d).transpose(1, 2)
            x = freq_tr(x.reshape(b * t, k, d)).view(b, t, k, d)
            if step:
                step(i + 1, n)
        x = self.final_norm(x)
        return torch.cat(
            [self._stem(spec, m(x).float(), length) for m in self.mask_estimators], dim=1
        )

    def _stem(self, spec: torch.Tensor, mask: torch.Tensor, length: int) -> torch.Tensor:
        b, fs, t = spec.shape
        mask = torch.view_as_complex(mask.view(b, t, -1, 2).permute(0, 2, 1, 3).contiguous())
        if self.mel:
            total = torch.zeros_like(spec).index_add_(1, self.freq_indices, mask)
            mask = total / self.bands_per_freq[:, None].clamp(min=1e-8)
        spec = (spec * mask).view(b, fs // 2, 2, t).transpose(1, 2).reshape(b * 2, fs // 2, t)
        spec[:, 0] = 0.0
        return torch.istft(spec, self.n_fft, self.hop, window=self.window, length=length).view(
            b, 2, length
        )
