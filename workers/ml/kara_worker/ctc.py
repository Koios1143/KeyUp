"""CTC forced alignment with optional time windows per label."""

from __future__ import annotations

from dataclasses import dataclass

import numpy as np

STAR = -1  # label id: any sung sound that is not in the vocabulary


@dataclass
class Spans:
    start: np.ndarray  # first frame of each label
    end: np.ndarray  # one past its last frame
    score: np.ndarray  # mean log-probability over those frames
    total: float  # mean log-probability of the whole path


def extend(
    logp: np.ndarray, blank: int, star_penalty: float = 1.5, filler_penalty: float = 2.5
) -> np.ndarray:
    """Adds two columns: STAR (id V) and a gap filler (id V+1) that is blank or, at a price, any sound."""
    best = np.delete(logp, blank, axis=1).max(axis=1)
    star = best - star_penalty
    return np.column_stack((logp, star, np.maximum(logp[:, blank], best - filler_penalty)))


def align(
    logp: np.ndarray,
    labels: list[int],
    blank: int,
    lo: np.ndarray | None = None,
    hi: np.ndarray | None = None,
    gaps: set[int] | None = None,
    check=None,
) -> Spans | None:
    """Best monotonic path. logp: output of `extend`, (frames, V + 2).

    lo/hi: half-open frame window per label. gaps: indices of labels that begin a line;
    the pause before them (and after the last label) may absorb sounds that are not in the
    text. Returns None when the windows allow no path.
    """
    t_n, n = logp.shape[0], len(labels)
    if n == 0 or t_n == 0:
        return None
    v = logp.shape[1] - 2
    lab = np.array([v if x == STAR else x for x in labels])
    s_n = 2 * n + 1
    col = np.full(s_n, blank)
    col[1::2] = lab
    for g in (gaps or set()) | {0}:
        col[2 * g] = v + 1
    col[-1] = v + 1
    # A label may follow the previous one directly unless both are the same symbol.
    skip = np.zeros(s_n, bool)
    skip[3::2] = lab[1:] != lab[:-1]
    first, last = np.zeros(s_n, np.int64), np.full(s_n, t_n, np.int64)
    if lo is not None and hi is not None:
        lo = np.minimum.accumulate(np.asarray(lo)[::-1])[::-1]  # keep the windows monotonic
        hi = np.maximum.accumulate(np.asarray(hi))
        first[1::2], last[1::2] = lo, hi
        first[2::2], last[:-1:2] = lo, hi  # blanks reach from the previous label to the next
        last[-1], first[0] = t_n, 0
    neg = np.float32(-1e9)
    score = np.full(
        s_n + 2, neg, np.float32
    )  # two unreachable states in front, so score[s + 2] is state s
    back = np.zeros((t_n, s_n), np.uint8)
    score[2] = logp[0, col[0]]
    if first[1] <= 0:
        score[3] = logp[0, col[1]]
    # Only states whose window is open can hold a path; both bounds move forward.
    s_lo = np.searchsorted(last, np.arange(t_n), side="right")
    s_hi = np.searchsorted(first, np.arange(t_n), side="right")
    for t in range(1, t_n):
        i, j = int(s_lo[t]), int(min(s_hi[t], 2 * t + 2))
        if i >= j:
            return None
        best = score[i + 2 : j + 2].copy()
        choice = np.zeros(j - i, np.uint8)
        for k, cand in ((1, score[i + 1 : j + 1]), (2, np.where(skip[i:j], score[i:j], neg))):
            better = cand > best
            best[better] = cand[better]
            choice[better] = k
        score[: i + 2] = neg
        score[i + 2 : j + 2] = best + logp[t, col[i:j]]
        back[t, i:j] = choice
        if check and t % 2000 == 0:
            check()
    score = score[2:]
    s = s_n - 1 if score[-1] >= score[-2] else s_n - 2
    if score[s] < -1e8:
        return None
    total = float(score[s]) / t_n
    path = np.empty(t_n, np.int64)
    for t in range(t_n - 1, -1, -1):
        path[t] = s
        s -= int(back[t, s])
    start, end, sc = np.empty(n, np.int64), np.empty(n, np.int64), np.empty(n, np.float32)
    own = logp[np.arange(t_n), col[path]]
    for k in range(n):
        i, j = np.searchsorted(path, [2 * k + 1, 2 * k + 2])
        start[k], end[k], sc[k] = i, j, own[i:j].mean() if j > i else -20.0
    return Spans(start, end, sc, total)
