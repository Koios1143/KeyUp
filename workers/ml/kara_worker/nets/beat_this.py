"""Beat This! beat tracker, inference only.

Derived from CPJKU/beat_this (MIT, (c) 2024 Institute of Computational Perception,
JKU Linz). Parameter names match the published checkpoints.
"""

from __future__ import annotations

from collections import OrderedDict

import torch
from torch import nn

from .roformer import Attention, FeedForward, Rotary, Transformer


class _Fn(nn.Module):
    def __init__(self, f):
        super().__init__()
        self.f = f

    def forward(self, x):
        return self.f(x)


class PartialFT(nn.Module):
    def __init__(self, dim: int, dim_head: int, rot: Rotary):
        super().__init__()
        h = dim // dim_head
        self.attnF, self.ffF = Attention(dim, h, dim_head, rot), FeedForward(dim)
        self.attnT, self.ffT = Attention(dim, h, dim_head, rot), FeedForward(dim)

    def forward(self, x):
        b, c, f, t = x.shape
        x = x.permute(0, 3, 2, 1).reshape(b * t, f, c)
        x = x + self.attnF(x)
        x = x + self.ffF(x)
        x = x.view(b, t, f, c).transpose(1, 2).reshape(b * f, t, c)
        x = x + self.attnT(x)
        x = x + self.ffT(x)
        return x.view(b, f, t, c).permute(0, 3, 1, 2)


class SumHead(nn.Module):
    def __init__(self, dim: int):
        super().__init__()
        self.beat_downbeat_lin = nn.Linear(dim, 2)

    def forward(self, x):
        beat, down = self.beat_downbeat_lin(x).float().unbind(-1)
        return beat + down, down


class BeatThis(nn.Module):
    def __init__(
        self,
        spect_dim: int = 128,
        transformer_dim: int = 512,
        ff_mult: int = 4,
        n_layers: int = 6,
        head_dim: int = 32,
        stem_dim: int = 32,
    ):
        super().__init__()
        rot = Rotary(head_dim)
        stem = nn.Sequential(
            OrderedDict(
                rearrange_tf=_Fn(lambda x: x.transpose(1, 2)),
                bn1d=nn.BatchNorm1d(spect_dim),
                add_channel=_Fn(lambda x: x.unsqueeze(1)),
                conv2d=nn.Conv2d(1, stem_dim, (4, 3), (4, 1), (0, 1), bias=False),
                bn2d=nn.BatchNorm2d(stem_dim),
                activation=nn.GELU(),
            )
        )
        dim, freqs, blocks = stem_dim, spect_dim // 4, []
        for _ in range(3):
            blocks.append(
                nn.Sequential(
                    OrderedDict(
                        partial=PartialFT(dim, head_dim, rot),
                        conv2d=nn.Conv2d(dim, dim * 2, (2, 3), (2, 1), (0, 1), bias=False),
                        norm=nn.BatchNorm2d(dim * 2),
                        activation=nn.GELU(),
                    )
                )
            )
            dim, freqs = dim * 2, freqs // 2
        self.frontend = nn.Sequential(
            OrderedDict(
                stem=stem,
                blocks=nn.Sequential(*blocks),
                concat=_Fn(lambda x: x.permute(0, 3, 1, 2).flatten(2)),
                linear=nn.Linear(dim * freqs, transformer_dim),
            )
        )
        self.transformer_blocks = Transformer(
            transformer_dim, n_layers, transformer_dim // head_dim, head_dim, rot, True
        )
        self.task_heads = SumHead(transformer_dim)

    def forward(self, spect):
        """(b, t, 128) -> beat and downbeat logits, 50 frames per second."""
        return self.task_heads(self.transformer_blocks(self.frontend(spect)))
