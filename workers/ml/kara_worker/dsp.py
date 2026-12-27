"""Signal helpers with no model dependencies."""

from __future__ import annotations

import math
from functools import lru_cache

import numpy as np


def mel_filterbank(
    sr: int,
    n_fft: int,
    n_mels: int,
    fmin: float = 0.0,
    fmax: float | None = None,
    htk: bool = False,
    norm: bool = True,
) -> np.ndarray:
    """Triangular mel filters, numerically equal to librosa.filters.mel."""
    fmax = fmax or sr / 2
    if htk:
        to_mel = lambda f: 2595.0 * np.log10(1.0 + np.asanyarray(f, float) / 700.0)
        to_hz = lambda m: 700.0 * (10.0 ** (m / 2595.0) - 1.0)
    else:
        sp, knee, step = 200.0 / 3, 1000.0, math.log(6.4) / 27.0

        def to_mel(f):
            f = np.asanyarray(f, float)
            return np.where(
                f >= knee, knee / sp + np.log(np.maximum(f, 1e-10) / knee) / step, f / sp
            )

        def to_hz(m):
            return np.where(m >= knee / sp, knee * np.exp(step * (m - knee / sp)), sp * m)

    pts = to_hz(np.linspace(to_mel(fmin), to_mel(fmax), n_mels + 2))
    freqs = np.fft.rfftfreq(n_fft, 1.0 / sr)
    ramps = np.subtract.outer(pts, freqs)
    d = np.diff(pts)
    w = np.zeros((n_mels, len(freqs)), np.float32)
    for i in range(n_mels):
        w[i] = np.maximum(0, np.minimum(-ramps[i] / d[i], ramps[i + 2] / d[i + 1]))
    if norm:
        w *= (2.0 / (pts[2:] - pts[:-2]))[:, None]
    return w


@lru_cache(8)
def _taps(up: int, down: int) -> np.ndarray:
    from scipy.signal import firwin

    m = max(up, down)
    half = 64 * m  # 64 zero crossings, > 110 dB stop band, passband to 0.955 of Nyquist
    return (firwin(2 * half + 1, 0.975 / m, window=("kaiser", 12.0)) * up).astype(np.float32)


def resample(x: np.ndarray, src: int, dst: int) -> np.ndarray:
    """Linear-phase polyphase resampling along the last axis. Output has ceil(n * dst / src) samples, with no delay."""
    if src == dst:
        return x
    from scipy.signal import upfirdn

    g = math.gcd(src, dst)
    up, down = dst // g, src // g
    h = _taps(up, down)
    half = (len(h) - 1) // 2
    n = -(-x.shape[-1] * up // down)
    pre = -half % down  # align the filter centre with an output sample
    y = upfirdn(
        np.concatenate((np.zeros(pre, h.dtype), h)),
        x.astype(np.float32, copy=False),
        up,
        down,
        axis=-1,
    )
    skip = (half + pre) // down
    y = y[..., skip : skip + n]
    if y.shape[-1] < n:
        y = np.pad(y, [(0, 0)] * (y.ndim - 1) + [(0, n - y.shape[-1])])
    return y.astype(np.float32, copy=False)


def fit_length(x: np.ndarray, n: int) -> np.ndarray:
    if x.shape[-1] >= n:
        return x[..., :n]
    return np.pad(x, [(0, 0)] * (x.ndim - 1) + [(0, n - x.shape[-1])])


def rms_db(x: np.ndarray, sr: int, hop_ms: float = 10.0, win_ms: float = 40.0) -> np.ndarray:
    """RMS level in dBFS. Frame i is centred on i * hop_ms; there are floor(n / hop) + 1 frames."""
    hop, win = sr * hop_ms / 1000, max(1, round(sr * win_ms / 1000))
    n = int(len(x) / hop) + 1
    c = np.concatenate(([0.0], np.cumsum(x.astype(np.float64) ** 2)))
    mid = np.round(np.arange(n) * hop).astype(np.int64)
    a, b = np.clip(mid - win // 2, 0, len(x)), np.clip(mid + win - win // 2, 0, len(x))
    return (10 * np.log10(np.maximum((c[b] - c[a]) / win, 1e-12))).astype(np.float32)


def runs(mask: np.ndarray) -> list[tuple[int, int]]:
    """Half-open index ranges where mask is true."""
    d = np.diff(np.concatenate(([0], np.asarray(mask, np.int8), [0])))
    return list(zip(np.flatnonzero(d == 1).tolist(), np.flatnonzero(d == -1).tolist()))
