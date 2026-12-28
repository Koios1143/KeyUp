"""Writes crates/kara-ml/assets/karaoke_split.onnx: the network that tells lead from backing vocals, for the native engine.

The file has the structure only. Every weight is a reference (file, offset, length) into the published checkpoint, whose
tensors are stored uncompressed; the app downloads that checkpoint and never ships any of it. Attention over time runs
in groups of bands, so that a small computer has the memory for it.

    python scripts/export_karaoke_graph.py karaoke_bs_roformer_anvuew.ckpt   (needs torch, onnx, onnxruntime)
"""

import io
import struct
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "workers" / "ml"))
import numpy as np
import onnx
import onnxruntime as ort
import torch
import torch.nn.functional as F
from kara_worker.nets.roformer import BandRoformer
from kara_worker.tasks.separate import ARCH

FRAMES, PARTS = 1001, 16
ckpt = Path(sys.argv[1])
out = ROOT / "crates/kara-ml/assets/karaoke_split.onnx"


def norm(m, x):
    return x / x.norm(dim=-1, keepdim=True).clamp(min=1e-12) * (m.gamma * m.scale)


class Net(torch.nn.Module):
    """(1, frames, 4 × 1025) to the mask of the same shape: per frequency left, right; each re, im.
    The same as BandRoformer, written for a small graph."""

    def __init__(self, net):
        super().__init__()
        self.net = net
        cos, sin = net.layers[0][0].layers[0][0].rotary_embed.table(FRAMES, torch.float32)
        self.register_buffer("cos", cos)
        self.register_buffer("sin", sin)

    def turn(self, x, n):
        half = torch.stack((-x[..., 1::2], x[..., ::2]), dim=-1).view(-1, n, 64)
        return x * self.cos[:n] + half * self.sin[:n]

    def attention(self, m, x, n, parts):
        y = norm(m.norm, x)
        q, k, v = (
            m.to_qkv(y)
            .view(-1, n, 3, m.heads, 64)
            .permute(2, 0, 3, 1, 4)
            .reshape(3, -1, n, 64)
            .unbind(0)
        )
        q, k = self.turn(q, n) / 8, self.turn(k, n).transpose(1, 2)
        size = q.shape[0] // parts
        out = [
            (q[i : i + size] @ k[i : i + size]).softmax(-1) @ v[i : i + size]
            for i in range(0, q.shape[0], size)
        ]
        out = (torch.cat(out) if parts > 1 else out[0]).view(-1, m.heads, n, 64)
        out = out * m.to_gates(y).transpose(1, 2).unsqueeze(-1).sigmoid()
        return m.to_out[0](out.transpose(1, 2).reshape(-1, n, m.heads * 64))

    def block(self, tr, x, n, parts=1):
        ((attn, ff),) = tr.layers
        x = self.attention(attn, x, n, parts) + x
        return ff.net[4](F.gelu(ff.net[1](norm(ff.net[0], x)))) + x

    def forward(self, x):
        split = self.net.band_split
        x = torch.stack(
            [
                f[1](norm(f[0], p))
                for p, f in zip(x[0].split(split.sizes, dim=-1), split.to_features)
            ]
        )
        bands = len(split.sizes)
        for time_tr, freq_tr in self.net.layers:  # bands × frames × dim, and the other way round
            x = self.block(time_tr, x, FRAMES, PARTS).transpose(0, 1)
            x = self.block(freq_tr, x, bands).transpose(0, 1)
        x = norm(self.net.final_norm, x)
        return torch.cat(
            [f(p) for p, f in zip(x.unbind(0), self.net.mask_estimators[0].to_freqs)], dim=-1
        )[None]


state = torch.load(ckpt, map_location="cpu", weights_only=True)
state = state.get("state_dict", state.get("state", state))
net = BandRoformer(**ARCH["bs-roformer-karaoke-anvuew"]["net"])
net.load_state_dict(state)
net.eval()
model = Net(net)
x = torch.randn(1, FRAMES, 4100)
buf = io.BytesIO()
with torch.no_grad():
    y = net.band_split(x)
    for time_tr, freq_tr in net.layers:
        y = time_tr(y[0].transpose(0, 1)).transpose(0, 1)
        y = freq_tr(y)[None]
    want = net.mask_estimators[0](net.final_norm(y)).numpy()
    torch.onnx.export(
        model,
        (x,),
        buf,
        input_names=["spectrum"],
        output_names=["mask"],
        opset_version=20,
        do_constant_folding=False,
        dynamo=False,
    )
m = onnx.load_from_string(buf.getvalue())

# Where the bytes of each tensor are in the checkpoint.
raw, places = ckpt.read_bytes(), {}
with zipfile.ZipFile(ckpt) as z:
    for i in z.infolist():
        if "/data/" in i.filename and i.compress_type == zipfile.ZIP_STORED:
            name, extra = struct.unpack("<HH", raw[i.header_offset + 26 : i.header_offset + 30])
            at = i.header_offset + 30 + name + extra
            places.setdefault(raw[at : at + i.file_size], at)
inside = 0
for t in m.graph.initializer:
    data = onnx.numpy_helper.to_array(t).tobytes()
    if t.data_type != onnx.TensorProto.FLOAT or data not in places:
        inside += len(data)
        print("in the file itself:", t.name, list(t.dims))
        continue
    t.ClearField("raw_data")
    t.data_location = onnx.TensorProto.EXTERNAL
    for k, v in [("location", ckpt.name), ("offset", places[data]), ("length", len(data))]:
        t.external_data.add(key=k, value=str(v))
assert inside == 2 * FRAMES * 64 * 4, "only the angles may be in this file"
for n in m.graph.node:
    n.ClearField("doc_string")
    for a in n.attribute:  # constants
        assert len(a.t.raw_data) < 4096
m.producer_name, m.doc_string = "karaoke", ""
out.write_bytes(m.SerializeToString())

(ckpt.parent / "check.onnx").write_bytes(out.read_bytes())
s = ort.InferenceSession(str(ckpt.parent / "check.onnx"), providers=["CPUExecutionProvider"])
got = s.run(None, {"spectrum": x.numpy()})[0]
(ckpt.parent / "check.onnx").unlink()
print(
    out.stat().st_size,
    "bytes, largest difference",
    float(np.abs(got - want).max()),
    "of",
    float(np.abs(want).max()),
)
