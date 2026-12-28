"""Writes crates/kara-dsp/assets/ear.bin from SwiftF0's model.onnx (MIT, https://github.com/lars76/swift-f0).

    uv run --no-project --with onnx python scripts/export_ear.py <model.onnx> crates/kara-dsp/assets/ear.bin

Layout, little endian: for the FFT sizes 512, 1024 and 2048, 128 times (first bin, bins) as u16 and then all mel weights
as f32; then weight and bias of each convolution as f32, in the order in which they run.
"""

import sys

import numpy as np
import onnx
from onnx import numpy_helper

MELS, SIZES = 128, (512, 1024, 2048)
SHAPES = [(12, 3, 3, 3), *[(12, 12, 7, 3)] * 2, *[(12, 12, 7, 1)] * 2, *[(12, 12, 5, 1)] * 2, *[(12, 12, 3, 1)] * 4,
          *[(12, 12, 7, 3)] * 2, (4, 12, 3, 3), (4, 4, 5, 1), (1, 4, 1, 1), (16, 5, 3), (1, 16, 1)]  # fmt: skip


def main(source: str, target: str) -> None:
    graph = onnx.load(source).graph
    known = {i.name: numpy_helper.to_array(i) for i in graph.initializer}
    out = bytearray()
    banks = {}
    for node in graph.node:
        if node.op_type == "ScatterElements":
            at, weight = known[node.input[1]], known[node.input[2]]
            bins = 1 + int(at.max()) // MELS
            size = next(s for s in SIZES if s // 2 + 1 >= bins)
            bank = np.zeros((size // 2 + 1, MELS), np.float32)
            bank.reshape(-1)[at] = weight
            banks[size] = bank
    for size in SIZES:
        spans, weights = [], []
        for band in banks[size].T:
            used = np.flatnonzero(band)
            a, b = (int(used[0]), int(used[-1]) + 1) if len(used) else (0, 0)
            spans += [a, b - a]
            weights.append(band[a:b])
        out += np.array(spans, "<u2").tobytes() + np.concatenate(weights).astype("<f4").tobytes()
    convs = [n for n in graph.node if n.op_type == "Conv"]
    if [known[n.input[1]].shape for n in convs] != SHAPES:
        raise SystemExit("this is not the expected version of the model")
    for node in convs:
        out += (
            known[node.input[1]].astype("<f4").tobytes()
            + known[node.input[2]].astype("<f4").tobytes()
        )
    with open(target, "wb") as f:
        f.write(out)
    print(len(out), "bytes")


if __name__ == "__main__":
    main(*sys.argv[1:3])
