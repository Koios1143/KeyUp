"""FireRedASR2-AED, FireRedLID and FireRedVAD networks, inference only.

Derived from FireRedTeam/FireRedASR2S (Apache-2.0, (c) 2026 Xiaohongshu). Changes:
reduced to inference, key/value caching in the decoder, no torchaudio. Parameter
names match the published checkpoints.
"""

from __future__ import annotations

import math

import torch
import torch.nn.functional as F
from torch import nn


def _sinusoid(pos: torch.Tensor, d: int) -> torch.Tensor:
    div = torch.exp(torch.arange(0, d, 2).float() * -(math.log(10000.0) / d))
    pe = torch.zeros(len(pos), d)
    pe[:, 0::2] = torch.sin(pos[:, None] * div)
    pe[:, 1::2] = torch.cos(pos[:, None] * div)
    return pe


class Subsampling(nn.Module):
    def __init__(self, idim: int, d: int):
        super().__init__()
        self.conv = nn.Sequential(
            nn.Conv2d(1, 32, 3, 2), nn.ReLU(), nn.Conv2d(32, 32, 3, 2), nn.ReLU()
        )
        self.out = nn.Linear(32 * (((idim - 1) // 2 - 1) // 2), d)

    def forward(self, x, mask):
        x = self.conv(x.unsqueeze(1))
        n, c, t, d = x.shape
        return self.out(x.transpose(1, 2).reshape(n, t, c * d)), mask[:, :-2:2][:, :-2:2]


class ConvFeedForward(nn.Module):
    def __init__(self, d: int):
        super().__init__()
        self.net = nn.Sequential(
            nn.LayerNorm(d),
            nn.Linear(d, d * 4),
            nn.SiLU(),
            nn.Identity(),
            nn.Linear(d * 4, d),
            nn.Identity(),
        )

    def forward(self, x):
        return self.net(x) + x


class RelPosAttention(nn.Module):
    def __init__(self, h: int, d: int):
        super().__init__()
        self.h, self.dk = h, d // h
        self.w_qs, self.w_ks, self.w_vs = (nn.Linear(d, d, bias=False) for _ in range(3))
        self.layer_norm_q, self.layer_norm_k, self.layer_norm_v = (
            nn.LayerNorm(d) for _ in range(3)
        )
        self.fc = nn.Linear(d, d, bias=False)
        self.linear_pos = nn.Linear(d, d, bias=False)
        self.pos_bias_u = nn.Parameter(torch.zeros(h, self.dk))
        self.pos_bias_v = nn.Parameter(torch.zeros(h, self.dk))

    def _split(self, x):
        return x.view(x.shape[0], -1, self.h, self.dk).transpose(1, 2)

    def forward(self, x, pos, mask):
        q, k, v = (
            self._split(self.w_qs(self.layer_norm_q(x))),
            self._split(self.w_ks(self.layer_norm_k(x))),
            self._split(self.w_vs(self.layer_norm_v(x))),
        )
        p = self._split(self.linear_pos(pos))
        ac = torch.matmul(q + self.pos_bias_u[:, None], k.transpose(-2, -1))
        bd = torch.matmul(q + self.pos_bias_v[:, None], p.transpose(-2, -1))
        n, h, t1, t2 = bd.shape
        bd = (
            F.pad(bd, (1, 0))
            .view(n, h, t2 + 1, t1)[:, :, 1:]
            .view(n, h, t1, t2)[..., : t2 // 2 + 1]
        )
        a = ((ac + bd) / self.dk**0.5).masked_fill(~mask[:, None, None], float("-inf"))
        a = torch.softmax(a, dim=-1)
        return self.fc(torch.matmul(a, v).transpose(1, 2).reshape(n, t1, -1)) + x


class ConvModule(nn.Module):
    def __init__(self, d: int, k: int):
        super().__init__()
        self.pre_layer_norm = nn.LayerNorm(d)
        self.pointwise_conv1 = nn.Conv1d(d, d * 4, 1, bias=False)
        self.depthwise_conv = nn.Conv1d(
            d * 2, d * 2, k, padding=(k - 1) // 2, groups=d * 2, bias=False
        )
        self.batch_norm = nn.LayerNorm(d * 2)
        self.pointwise_conv2 = nn.Conv1d(d * 2, d, 1, bias=False)

    def forward(self, x, mask):
        off = ~mask[:, None]
        y = self.pre_layer_norm(x).transpose(1, 2).masked_fill(off, 0.0)
        y = self.depthwise_conv(F.glu(self.pointwise_conv1(y), dim=1))
        y = F.silu(self.batch_norm(y.transpose(1, 2))).transpose(1, 2)
        return self.pointwise_conv2(y).masked_fill(off, 0.0).transpose(1, 2) + x


class ConformerBlock(nn.Module):
    def __init__(self, d: int, h: int, k: int):
        super().__init__()
        self.ffn1, self.mhsa, self.conv, self.ffn2, self.layer_norm = (
            ConvFeedForward(d),
            RelPosAttention(h, d),
            ConvModule(d, k),
            ConvFeedForward(d),
            nn.LayerNorm(d),
        )

    def forward(self, x, pos, mask):
        x = 0.5 * x + 0.5 * self.ffn1(x)
        x = self.conv(self.mhsa(x, pos, mask), mask)
        return self.layer_norm(0.5 * x + 0.5 * self.ffn2(x))


class Encoder(nn.Module):
    SUBSAMPLING = 4

    def __init__(self, idim: int, layers: int, h: int, d: int, k: int):
        super().__init__()
        self.d = d
        self.input_preprocessor = Subsampling(idim, d)
        self.layer_stack = nn.ModuleList(ConformerBlock(d, h, k) for _ in range(layers))

    def forward(self, feats, lengths):
        """(n, t, 80), (n,) -> encoder output (n, t/4, d) and its mask."""
        feats = F.pad(feats, (0, 0, 0, 6))
        mask = torch.arange(feats.shape[1], device=feats.device)[None] < lengths[:, None]
        x, mask = self.input_preprocessor(feats, mask)
        t = x.shape[1]
        pos = _sinusoid(torch.arange(t - 1, -t, -1).float(), self.d)[None].to(x)
        for layer in self.layer_stack:
            x = layer(x, pos, mask)
        return x, mask


class DecAttention(nn.Module):
    def __init__(self, d: int, h: int):
        super().__init__()
        self.h, self.dk = h, d // h
        self.w_qs, self.w_ks, self.w_vs, self.fc = (
            nn.Linear(d, d),
            nn.Linear(d, d, bias=False),
            nn.Linear(d, d),
            nn.Linear(d, d),
        )

    def split(self, x):
        return x.view(x.shape[0], -1, self.h, self.dk).transpose(1, 2)

    def kv(self, x):
        return self.split(self.w_ks(x)), self.split(self.w_vs(x))

    def forward(self, q, k, v, mask=None):
        out = F.scaled_dot_product_attention(self.split(self.w_qs(q)), k, v, attn_mask=mask)
        return self.fc(out.transpose(1, 2).reshape(q.shape[0], q.shape[1], -1))


class DecFeedForward(nn.Module):
    def __init__(self, d: int):
        super().__init__()
        self.w_1, self.w_2 = nn.Linear(d, d * 4), nn.Linear(d * 4, d)

    def forward(self, x):
        return self.w_2(F.gelu(self.w_1(x)))


class DecLayer(nn.Module):
    def __init__(self, d: int, h: int):
        super().__init__()
        self.self_attn_norm, self.self_attn = nn.LayerNorm(d), DecAttention(d, h)
        self.cross_attn_norm, self.cross_attn = nn.LayerNorm(d), DecAttention(d, h)
        self.mlp_norm, self.mlp = nn.LayerNorm(d), DecFeedForward(d)

    def forward(self, x, past, cross, mask):
        """x: (n, 1, d), the newest token only."""
        y = self.self_attn_norm(x)
        k, v = self.self_attn.kv(y)
        if past is not None:
            k, v = torch.cat((past[0], k), 2), torch.cat((past[1], v), 2)
        x = x + self.self_attn(y, k, v)
        x = x + self.cross_attn(self.cross_attn_norm(x), *cross, mask)
        return x + self.mlp(self.mlp_norm(x)), (k, v)


class Decoder(nn.Module):
    def __init__(self, sos: int, eos: int, pad: int, odim: int, layers: int, h: int, d: int):
        super().__init__()
        self.sos, self.eos, self.d = sos, eos, d
        self.tgt_word_emb = nn.Embedding(odim, d, padding_idx=pad)
        self.layer_stack = nn.ModuleList(DecLayer(d, h) for _ in range(layers))
        self.tgt_word_prj = nn.Linear(d, odim, bias=False)
        self.tgt_word_prj.weight = self.tgt_word_emb.weight
        self.layer_norm_out = nn.LayerNorm(d)

    def probabilities(self, enc, ids: list[int]) -> torch.Tensor:
        """For one input, the distribution of the next token after each prefix of ids."""
        cross = [layer.cross_attn.kv(enc) for layer in self.layer_stack]
        past: list = [None] * len(self.layer_stack)
        pe, out = _sinusoid(torch.arange(len(ids)).float(), self.d).to(enc), []
        for i, k in enumerate(ids):
            x = self.tgt_word_emb(torch.tensor([[k]], device=enc.device)) * self.d**0.5 + pe[i]
            for j, layer in enumerate(self.layer_stack):
                x, past[j] = layer(x, past[j], cross[j], None)
            out.append(self.tgt_word_prj(self.layer_norm_out(x))[0, 0].float().softmax(-1))
        return torch.stack(out)

    def beam_search(
        self,
        enc,
        enc_mask,
        beam: int = 3,
        max_len: int = 0,
        smoothing: float = 1.25,
        length_penalty: float = 0.6,
        on_step=None,
    ):
        """Returns, per input, the token ids and the probability of each token."""
        n, t, _ = enc.shape
        dev, b = enc.device, beam
        max_len = min(max_len or t, 1024)
        enc = enc.repeat_interleave(b, 0)
        mask = enc_mask.repeat_interleave(b, 0)[:, None, None]
        cross = [layer.cross_attn.kv(enc) for layer in self.layer_stack]
        pasts: list = [None] * len(self.layer_stack)
        ys = torch.full((n * b, 1), self.sos, device=dev)
        conf = torch.zeros(n * b, 1, device=dev)
        scores = torch.tensor([0.0] + [-1e10] * (b - 1), device=dev).repeat(n)
        done = torch.zeros(n * b, dtype=torch.bool, device=dev)
        pe = _sinusoid(torch.arange(max_len + 1).float(), self.d).to(enc)
        first = torch.tensor([0.0] + [-1e10] * (b - 1), device=dev)
        rows = torch.arange(n, device=dev)[:, None] * b
        for i in range(max_len):
            x = self.tgt_word_emb(ys[:, -1:]) * self.d**0.5 + pe[i]
            for j, layer in enumerate(self.layer_stack):
                x, pasts[j] = layer(x, pasts[j], cross[j], mask)
            logp = F.log_softmax(
                self.tgt_word_prj(self.layer_norm_out(x))[:, 0].float() / smoothing, dim=-1
            )
            top, ids = logp.topk(b, dim=1)
            top = torch.where(done[:, None], first[None], top)
            ids = torch.where(done[:, None], self.eos, ids)
            scores, pick = (scores[:, None] + top).view(n, b * b).topk(b, dim=1)
            scores = scores.view(-1)
            src = (pick // b + rows).view(-1)
            new = ids.view(n, b * b).gather(1, pick).view(-1, 1)
            ys = torch.cat((ys[src], new), 1)
            conf = torch.cat((conf[src], top.view(n, b * b).gather(1, pick).view(-1, 1)), 1)
            pasts = [(k[src], v[src]) for k, v in pasts]
            done = new[:, 0] == self.eos
            if on_step:
                on_step()
            if bool(done.all()):
                break
        length = (ys != self.eos).sum(-1).float()
        final = (scores / ((5 + length) / 6) ** length_penalty).view(n, b)
        best = final.argmax(1) + rows[:, 0]
        out = []
        for y, c in zip(ys[best].tolist(), conf[best].exp().tolist()):
            end = y.index(self.eos) if self.eos in y else len(y)
            out.append((y[1:end], c[1:end]))
        return out


class Ctc(nn.Module):
    def __init__(self, odim: int, d: int):
        super().__init__()
        self.ctc_lo = nn.Linear(d, odim)

    def forward(self, x):
        return F.log_softmax(self.ctc_lo(x).float(), dim=-1)


class FireRedAed(nn.Module):
    """ASR model with a CTC head, or the language identifier when `lid`."""

    def __init__(self, a, lid: bool = False):
        super().__init__()
        self.encoder = Encoder(a.idim, a.n_layers_enc, a.n_head, a.d_model, a.kernel_size)
        if lid:
            self.lid_decoder = Decoder(
                a.sos_id, a.eos_id, a.pad_id, a.lid_odim, a.n_layers_lid_dec, a.n_head, a.d_model
            )
        else:
            self.decoder = Decoder(
                a.sos_id, a.eos_id, a.pad_id, a.odim, a.n_layers_dec, a.n_head, a.d_model
            )
            self.ctc = Ctc(a.odim, a.d_model)


class Fsmn(nn.Module):
    def __init__(self, p: int, n1: int, s1: int, n2: int, s2: int):
        super().__init__()
        self.n1, self.s1, self.n2, self.s2 = n1, s1, n2, s2
        self.lookback_filter = nn.Conv1d(
            p, p, n1, padding=(n1 - 1) * s1, dilation=s1, groups=p, bias=False
        )
        self.lookahead_filter = (
            nn.Conv1d(p, p, n2, padding=(n2 - 1) * s2, dilation=s2, groups=p, bias=False)
            if n2 > 0
            else nn.Identity()
        )

    def forward(self, x):
        x = x.transpose(1, 2)
        back = self.lookback_filter(x)
        y = x + (back[:, :, : -(self.n1 - 1) * self.s1] if self.n1 > 1 else back)
        if self.n2 > 0 and x.shape[2] > 1:
            y = y + F.pad(self.lookahead_filter(x)[:, :, self.n2 * self.s2 :], (0, self.s2))
        return y.transpose(1, 2)


class FsmnBlock(nn.Module):
    def __init__(self, h: int, p: int, *a):
        super().__init__()
        self.fc1, self.fc2, self.fsmn = (
            nn.Sequential(nn.Linear(p, h), nn.ReLU()),
            nn.Linear(h, p, bias=False),
            Fsmn(p, *a),
        )

    def forward(self, x):
        return self.fsmn(self.fc2(self.fc1(x))) + x


class Dfsmn(nn.Module):
    def __init__(self, d, r, m, h, p, *a):
        super().__init__()
        self.fc1, self.fc2 = (
            nn.Sequential(nn.Linear(d, h), nn.ReLU()),
            nn.Sequential(nn.Linear(h, p), nn.ReLU()),
        )
        self.fsmn1 = Fsmn(p, *a)
        self.fsmns = nn.ModuleList(FsmnBlock(h, p, *a) for _ in range(r - 1))
        dnn: list[nn.Module] = [nn.Linear(p, h), nn.ReLU(), nn.Identity()]
        for _ in range(m - 1):
            dnn += [nn.Linear(h, h), nn.ReLU(), nn.Identity()]
        self.dnns = nn.Sequential(*dnn)

    def forward(self, x):
        x = self.fsmn1(self.fc2(self.fc1(x)))
        for f in self.fsmns:
            x = f(x)
        return self.dnns(x)


class FireRedVad(nn.Module):
    """(1, t, 80) -> per-frame probability of speech, singing and music, 100 frames per second."""

    def __init__(self, a):
        super().__init__()
        self.dfsmn = Dfsmn(a.idim, a.R, a.M, a.H, a.P, a.N1, a.S1, a.N2, a.S2)
        self.out = nn.Linear(a.H, a.odim)

    def forward(self, x):
        return torch.sigmoid(self.out(self.dfsmn(x)))
