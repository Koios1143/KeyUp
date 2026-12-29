import numpy as np
import pytest

from kara_worker import audio, ctc, dsp, text
from kara_worker.tasks import melody as mel
from kara_worker.vad import Activity, activity, phrases


def test_resample_roundtrip_and_length():
    sr, n = 48000, 48123
    x = np.sin(2 * np.pi * 1000 * np.arange(n) / sr).astype(np.float32)
    y = dsp.resample(x, sr, 44100)
    assert len(y) == -(-n * 44100 // sr)
    ref = np.sin(2 * np.pi * 1000 * np.arange(len(y)) / 44100)
    assert np.abs(y - ref)[2000:-2000].max() < 1e-4


def test_flac_roundtrip(tmp_path):
    x = np.random.default_rng(0).uniform(-0.5, 0.5, (2, 5000)).astype(np.float32)
    audio.write_flac(tmp_path / "a.flac", x)
    y, sr = audio.read(tmp_path / "a.flac")
    assert sr == 48000 and y.shape == x.shape and np.abs(x - y).max() < 2e-7
    assert not list(tmp_path.glob("*.part"))


def _emission(seq, frames, v=6):
    """Peaky CTC output: (label, frame) pairs, blank elsewhere."""
    p = np.full((frames, v), -9.0, np.float32)
    p[:, 0] = -0.01
    for k, t in seq:
        p[t], p[t, k] = -9.0, -0.01
    return p


def test_ctc_places_labels():
    seq = [(1, 5), (1, 9), (2, 20), (3, 40)]
    s = ctc.align(ctc.extend(_emission(seq, 50), 0), [1, 1, 2, 3], 0)
    assert s.start.tolist() == [5, 9, 20, 40]


def test_ctc_windows_choose_the_right_repeat():
    seq = [(1, 5), (2, 6), (1, 30), (2, 31)]
    e = ctc.extend(_emission(seq, 50), 0)
    s = ctc.align(e, [1, 2], 0, np.array([25, 25]), np.array([45, 45]))
    assert s.start.tolist() == [30, 31]
    assert (
        ctc.align(e, [1, 2, 3], 0, np.array([10, 10, 10]), np.array([11, 11, 11])) is None
    )  # no room


def test_ctc_star_and_unknown_sounds():
    seq = [(4, 3), (5, 4), (1, 10), (3, 15), (2, 20)]  # 4 5 are an ad-lib that is not in the text
    s = ctc.align(ctc.extend(_emission(seq, 30), 0), [1, ctc.STAR, 2], 0)
    assert s.start[0] == 10 and s.start[1] == 15 and s.start[2] == 20


def test_ctc_matches_brute_force():
    rng = np.random.default_rng(3)
    for _ in range(30):
        t, lab = int(rng.integers(4, 7)), rng.integers(1, 4, int(rng.integers(1, 3))).tolist()
        logp = np.log(rng.dirichlet(np.ones(4), t)).astype(np.float32)
        e = np.column_stack((logp, np.full(t, -50, np.float32), logp[:, 0]))  # filler equals blank
        best = -1e9
        for path in np.ndindex(*(4,) * t):
            out = [k for i, k in enumerate(path) if k and (i == 0 or path[i - 1] != k)]
            if out == lab:
                best = max(best, sum(logp[i, k] for i, k in enumerate(path)))
        s = ctc.align(e, lab, 0)
        if best < -1e8:
            assert s is None
        else:
            assert s.total * t == pytest.approx(best, abs=1e-3)


def _tone(sr, parts):
    return np.concatenate(
        [a * np.sin(2 * np.pi * f * np.arange(int(sr * s)) / sr) for f, a, s in parts]
    ).astype(np.float32)


def test_activity_and_phrases():
    x = _tone(16000, [(200, 0.0, 1), (200, 0.3, 3), (200, 0.0, 2), (200, 0.3, 40)])
    act = activity(None, x)
    spans = act.spans()
    assert len(spans) == 2 and abs(spans[0][0] - 1000) < 60 and abs(spans[0][1] - 4000) < 60
    p = phrases(act)
    assert all(b - a <= 28400 for a, b in p) and p[-1][1] >= 45900
    assert all(x[1] <= y[0] for x, y in zip(p, p[1:]))
    assert activity(None, np.zeros(16000, np.float32)).spans() == []


def test_notes_from_f0():
    m = np.zeros(300)
    m[20:100] = 60.2 + 0.4 * np.sin(np.arange(80) / 2.5)  # vibrato stays one note
    m[100:180] = 64.2
    m[200:203] = 70  # too short
    n = mel.notes_from_f0(m)
    assert [round(k[2]) for k in n] == [60, 64]
    assert abs(n[0][0] - 0.2) < 0.02 and abs(n[1][0] - 1.0) < 0.03 and abs(n[1][1] - 1.8) < 0.02


def test_clean_f0_and_tempo():
    m = np.full(100, 60.0)
    m[40:45] = 72.0
    m[70:72] = 0
    c = mel.clean_f0(m, np.ones(100, bool))
    assert np.allclose(c, 60)
    assert mel.tempo(np.arange(20) * 0.5) == 120.0 and mel.tempo(np.array([1.0])) is None
    y = np.full(200, -5.0)
    y[[25, 26, 75, 125]] = [2, 2, 3, 1]
    assert np.allclose(mel._peaks(y), [0.51, 1.5, 2.5])


def test_sustain_follows_the_level():
    from kara_worker.tasks.align import _sustain

    db = np.full(1000, -80.0)
    db[100:400] = -20
    act = Activity(db, db > -50, None)
    assert abs(_sustain(act, 1000, 1200, None, False) - 4000) <= 10
    assert _sustain(act, 1000, 1200, 1300, True) == 1300  # legato


def test_choir_has_no_lead():
    from kara_worker.tasks.separate import no_lead

    v = np.tile(_tone(48000, [(220, 0.3, 4)]), (2, 1))
    assert no_lead(v, v * 1e-3)
    assert not no_lead(v, v * 0.7)
    half = v.copy()
    half[:, : int(v.shape[1] * 0.3)] = 0  # a rest for the lead is normal
    assert not no_lead(v, half)
    assert not no_lead(np.zeros_like(v), np.zeros_like(v))


class _FakeNet:
    """An aligner whose vocabulary is a-z, with 20 ms frames."""

    id, style, bert, sep, blank = "hubert-en", "roman", False, None, 0
    vocab = {c: i + 1 for i, c in enumerate("abcdefghijklmnopqrstuvwxyz")}


def _place(lines, sung, frames=500, **kw):
    from kara_worker.context import Ctx
    from kara_worker.tasks.align import place

    db = np.full(frames * 2, -80.0)
    logp = _emission([], frames, 27)
    for word, t in sung:
        db[t * 2 : t * 2 + 40] = -20
        for i, c in enumerate(word):
            logp[t + i] = -9
            logp[t + i, _FakeNet.vocab[c]] = -0.01
    return place(_FakeNet(), logp, Activity(db, db > -50, None), lines, "en", Ctx(), **kw)


def test_place_repeated_line_punctuation_and_order():
    sung = [("love", 50), ("me", 80), ("love", 300), ("me", 330)]
    line = lambda i, **k: {"id": str(i), "text": "love me", "tokens": ["love", "me", "!"], **k}
    out = _place([line(1), line(2)], sung)
    s = [[t["start_ms"] for t in l["tokens"]] for l in out]
    assert np.allclose([s[0][0], s[0][1], s[1][0], s[1][1]], [975, 1575, 5975, 6575])
    for l in out:
        t = l["tokens"]
        assert t[2]["start_ms"] == t[2]["end_ms"] == t[1]["end_ms"]
        assert all(
            a["end_ms"] <= b["start_ms"] and a["end_ms"] >= a["start_ms"] for a, b in zip(t, t[1:])
        )
        assert t[0]["confidence"] > 0.9
    # Only the second repeat is asked for, by its time.
    out = _place([line(2, start_ms=5800, end_ms=7000)], sung)
    assert abs(out[0]["tokens"][0]["start_ms"] - 5975) < 1


def test_place_ignores_times_of_another_recording():
    sung = [("love", 50), ("you", 80)]
    out = _place(
        [
            {
                "id": "a",
                "text": "love you",
                "tokens": ["love", "you"],
                "start_ms": 7000,
                "end_ms": 8000,
            }
        ],
        sung,
    )
    assert abs(out[0]["tokens"][0]["start_ms"] - 975) < 1


def test_place_without_any_words():
    out = _place(
        [{"id": "a", "text": "...", "tokens": ["..."], "start_ms": 1000, "end_ms": 2000}],
        [("a", 50)],
    )
    assert out[0]["tokens"] == [{"start_ms": 1000, "end_ms": 2000, "confidence": 0.0}]


def test_agreement_outvotes_one_wrong_model():
    from kara_worker.tasks.align import agree

    one = lambda *a: [
        {"id": "x", "tokens": [{"start_ms": s, "end_ms": s + 300, "confidence": c} for s, c in a]}
    ]
    good = one((1000, 0.8), (1500, 0.8), (2000, 0.8))
    t = agree(
        [
            good,
            one((1010, 0.7), (1520, 0.7), (3400, 0.2)),
            one((990, 0.9), (1490, 0.9), (2020, 0.9)),
        ]
    )[0]["tokens"]
    assert [k["start_ms"] for k in t] == [1000, 1500, 2020]
    assert all(a["end_ms"] <= b["start_ms"] for a, b in zip(t, t[1:]))
    split = agree([good, one((1000, 0.8), (1500, 0.8), (2900, 0.8))])[0]["tokens"]
    assert [k["start_ms"] for k in split] == [1000, 1500, 2000]  # no invented time between the two
    assert split[2]["confidence"] < split[1]["confidence"]


def test_audio_limits(tmp_path, monkeypatch):
    """Hours of silence, and playlists that make ffmpeg open something else."""
    import shutil
    import subprocess

    import soundfile as sf

    from kara_worker import audio
    from kara_worker.errors import WorkerError

    monkeypatch.setattr(audio, "MAX_SECONDS", 4)
    good, long = tmp_path / "good.flac", tmp_path / "long.flac"
    sf.write(good, np.zeros(8000 * 4), 8000)
    sf.write(long, np.zeros(8000 * 9), 8000)
    assert audio.read(good)[0].shape == (1, 32000)
    with pytest.raises(WorkerError, match="longer"):
        audio.read(long)
    # A rate or a number of channels that would need gigabytes.
    fast, wide = tmp_path / "fast.wav", tmp_path / "wide.wav"
    sf.write(fast, np.zeros(100), audio.MAX_RATE + 1)
    sf.write(wide, np.zeros((8000, 500)), 8000)
    monkeypatch.setattr(audio, "MAX_SAMPLES", 8000 * 400)
    for p in (fast, wide):
        with pytest.raises(WorkerError, match="too much data"):
            audio.read(p)
    exe = shutil.which("ffmpeg")
    if not exe:
        pytest.skip("no ffmpeg")
    mkv, listed = tmp_path / "long.mkv", tmp_path / "list.m4a"
    subprocess.run(
        [
            exe,
            "-v",
            "error",
            "-i",
            str(long),
            "-c:a",
            "libopus",
            "-f",
            "matroska",
            "-live",
            "1",
            str(mkv),
        ],
        check=True,
    )
    with pytest.raises(WorkerError, match="longer"):
        audio.read(mkv)
    listed.write_text(f"ffconcat version 1.0\nfile '{good.as_posix()}'\n")
    with pytest.raises(WorkerError, match="cannot decode"):
        audio.read(listed)


def _line(*parts):
    return np.concatenate([np.full(n, float(m)) for m, n in parts])


def _voiced(midi, sr=16000):
    f = 440 * 2 ** ((np.repeat(midi, sr // 100) - 69) / 12)
    ph = 2 * np.pi * np.cumsum(f) / sr
    return sum(np.sin(h * ph) / h for h in range(1, 8)).astype(np.float32) * 0.2


def test_second_opinion_hears_the_pitch_apart_from_the_octave():
    from kara_worker.tasks.melody import second_opinion

    m = _line((60, 50), (67, 50), (64, 50))
    for x in (_voiced(m), _voiced(m) + 0.5 * _voiced(m + 4)):  # alone, and with a third 6 dB below
        got = second_opinion(x, len(m))
        heard = got > 0
        assert heard.mean() > 0.8
        assert (np.abs((got - m + 6) % 12 - 6)[heard] < 0.5).mean() > 0.9
    assert not second_opinion(np.zeros(16000, np.float32), 100).any()


def test_refine_splits_corrects_and_moves_borders():
    from kara_worker.tasks.melody import refine

    m = _line((62, 20), (64, 30), (0, 10), (67, 20), (65, 20))
    near = lambda got, want: (
        len(got) == len(want) and all(np.allclose(g, w, atol=0.025) for g, w in zip(got, want))
    )
    # One note over two held pitches.
    assert near(
        refine([(0.0, 0.5, 64.0), (0.6, 0.8, 67.0), (0.8, 1.0, 65.0)], m, m),
        [(0, 0.2, 62), (0.2, 0.5, 64), (0.6, 0.8, 67), (0.8, 1.0, 65)],
    )
    # A border 100 ms early, one 100 ms late, and a pitch that is not sung.
    assert near(refine([(0.0, 0.1, 62.0), (0.1, 0.5, 64.0)], m, m), [(0, 0.2, 62), (0.2, 0.5, 64)])
    assert near(refine([(0.0, 0.3, 62.0), (0.3, 0.5, 64.0)], m, m), [(0, 0.2, 62), (0.2, 0.5, 64)])
    assert near(refine([(0.6, 0.8, 69.0)], m, m), [(0.6, 0.8, 67)])


def test_refine_keeps_a_note_when_the_curve_is_unsure_or_only_slides():
    from kara_worker.tasks.melody import refine

    m = _line((62, 20), (64, 30))
    note = [(0.0, 0.5, 64.0)]
    assert refine(note, m, np.zeros(50)) == note  # nothing confirms the curve
    assert refine(note, m, m + 5) == note  # another pitch is heard
    assert refine(note, np.zeros(50), m) == note
    octave = _line((76, 50))
    assert refine(note, octave, octave) == note  # octaves are handled with the confidence
    slide = np.concatenate([np.linspace(61, 64, 12), np.full(30, 64.0), np.linspace(64, 60, 8)])
    vibrato = 64 + 0.8 * np.sin(2 * np.pi * 5.5 * np.arange(50) / 100)
    for c in (slide, vibrato):
        assert refine(note, c, c) == note


def test_confidence_marks_notes_that_nothing_confirms():
    from kara_worker.tasks.melody import UNSURE, _confidence

    m = _line((62, 40), (0, 20), (62, 10), (64, 10))
    assert _confidence(m, (0.0, 0.4, 62.0), True)[0] == 1.0
    assert _confidence(m, (0.0, 0.4, 65.0), True) == (UNSURE, 65.0) and UNSURE < 0.3
    assert _confidence(m, (0.4, 0.6, 62.0), True)[0] == UNSURE
    assert _confidence(m, (0.0, 0.4, 74.0), True) == (1.0, 62.0)
    assert 0.3 <= _confidence(m, (0.6, 0.8, 62.0), True)[0] < 1


def test_lines_without_notes_are_looked_at_again():
    midi = np.zeros(1000)
    midi[100:300] = 60
    midi[320:500] = 62  # a short breath in between
    midi[700:740] = 64  # too short to be a line
    midi[800:950] = 65
    assert mel.overlooked([(8.0, 9.5, 65.0)], midi) == [(100, 500)]
    assert mel.overlooked([(1.0, 5.0, 60.0), (8.03, 9.46, 65.0)], midi) == []


def test_two_singers_with_different_words_at_once():
    from kara_worker.tasks.align import _alone, _take_better

    # One sings "bade" from 2 s, the other "koku" from 2.06 s; the emissions hold both.
    logp = _emission([], 400, 27)
    db = np.full(800, -80.0)
    for word, t in (("bade", 100), ("koku", 103), ("mina", 250)):
        db[t * 2 : t * 2 + 80] = -20
        for i, c in enumerate(word):
            logp[t + 8 * i] = np.maximum(logp[t + 8 * i], np.log(0.02))
            logp[t + 8 * i, _FakeNet.vocab[c]] = np.log(0.6)
            logp[t + 8 * i, 0] = np.log(0.2)
    from kara_worker.context import Ctx
    from kara_worker.tasks.align import place

    act = Activity(db, db > -50, None)
    lines = [
        {"id": "a", "tokens": ["bade"], "voice": "x", "start_ms": 2000, "end_ms": 2800},
        {"id": "b", "tokens": ["koku"], "voice": "y", "start_ms": 2000, "end_ms": 2800},
        {"id": "c", "tokens": ["mina"], "start_ms": 5000, "end_ms": 5800},
    ]
    go = lambda ls: place(_FakeNet(), logp, act, ls, "en", Ctx())
    out, alone = go(lines), _alone(lines)
    assert alone == {"x": [0, 2], "y": [1, 2]}
    start = lambda i: out[i]["tokens"][0]["start_ms"]
    assert abs(start(0) - start(1)) > 200  # one after the other
    for v, mine in alone.items():
        _take_better(lines, out, mine, go([lines[i] for i in mine]), v, False)
    assert abs(start(0) - 2000) <= 40 and abs(start(1) - 2060) <= 40 and abs(start(2) - 5000) <= 40
    # Without names nothing is guessed.
    assert _alone([{**l, "voice": None} for l in lines]) == {} == _alone(lines[:1])


def _duet(man, woman, seconds=24):
    """Two voices as triangles of harmonics, silent where the pitch is 0."""
    sr, n = 44100, 44100 * seconds
    t = np.arange(n) / sr
    tone = lambda f: sum(np.sin(2 * np.pi * f * k * t) / k for k in range(1, 6)) * 0.1 * (f > 0)
    return [np.stack([v, v]).astype(np.float32) for v in (tone(man(t)), tone(woman(t)))]


def test_what_counts_as_a_duet():
    from kara_worker.tasks.voices import evidence, is_duet

    hz = lambda f: lambda t: np.full(len(t), float(f))
    turn = lambda f, k: lambda t: np.where((t // 6).astype(int) % 4 == k, f, 0.0)
    both = lambda f, k: lambda t: np.where((t // 6).astype(int) % 4 != k, f, 0.0)
    m, w = _duet(both(140, 1), both(250, 0))  # alone, alone, together, together
    got = evidence(m + w, m, w)
    assert (
        abs(got[0] - 0.25) < 0.03 and abs(got[1] - 0.25) < 0.03 and got[3] > 0.4 and is_duet(*got)
    )
    m, w = _duet(both(210, 1), both(210, 0))  # one voice, torn in two
    assert not is_duet(*evidence(m + w, m, w))
    m, w = _duet(turn(140, 9), hz(250))
    assert not is_duet(*evidence(m + w, m, w))


class _TwoVoices:
    """A model that tells the left from the right channel perfectly, but numbers them at random."""

    id, chunk = "fake", 44100 * 8

    def __init__(self):
        self.rng = np.random.default_rng(3)

    def _run(self, x, ctx, lo, hi):
        y = np.stack([x[0], x[0], x[1], x[1]])
        return y[[2, 3, 0, 1]] if self.rng.random() < 0.5 else y


def test_two_voices_stay_apart_although_the_model_numbers_them_anew():
    from kara_worker.context import Ctx
    from kara_worker.tasks import duet

    m, w = _duet(
        lambda t: np.where((t < 20) | (t > 32), 200.0, 0.0),
        lambda t: np.where((t > 6) & (t < 40), 250.0, 0.0),
        45,
    )
    x = np.stack([m[0], w[0]])
    y, loose = duet.split(_TwoVoices(), x, Ctx())
    assert np.isfinite(y).all() and y.shape == (4, x.shape[1]) and not loose
    first = y[0] if np.abs(y[0] - x[0]).max() < np.abs(y[2] - x[0]).max() else y[2]
    assert np.abs(first - x[0]).max() < 1e-3
    # Nothing at all, and less than a chunk.
    assert not duet.split(_TwoVoices(), np.zeros((2, 44100 * 20), np.float32), Ctx())[0].any()
    assert np.isfinite(duet.split(_TwoVoices(), x[:, 44100 * 10 : 44100 * 12], Ctx())[0]).all()


def test_nobody_is_followed_through_a_long_solo_by_guessing():
    from kara_worker.tasks.duet import follow, is_pair

    sing = lambda f, a, b: lambda t: np.where((t < a) | (t > b), f, 0.0)
    low, high = _duet(sing(150.0, 99, 99), sing(330.0, 12, 24), 40)
    y = np.concatenate([low, high])
    cut = 44100 * 24
    y[:, cut:] = y[[2, 3, 0, 1], cut:]
    assert follow(y, []) == [] and np.abs(y[0] - low[0])[cut + 4410 :].max() < 1e-6, (
        "clearly the other way around"
    )
    same = np.concatenate([low, low * np.repeat(high[:1] != 0, 2, axis=0)])
    (cut,) = follow(same.copy(), [])
    assert abs(cut / 44100 - 24) < 0.2
    assert (
        is_pair([0.23, 0.0, 0.12])
        and not is_pair([0.34, 0.05])
        and is_pair([0.1], True)
        and not is_pair([], True)
    )


def _sung(word, start, frames=200):
    logp = _emission([], frames, 27)
    for i, c in enumerate(word):
        logp[start + 3 * i] = -9
        logp[start + 3 * i, _FakeNet.vocab[c]] = -0.01
    return logp


def test_readings_are_judged_by_ear(monkeypatch):
    from kara_worker.context import Ctx
    from kara_worker.tasks import align

    heard = align.Heard("mms-fa", "roman", _FakeNet.vocab, 0, None, False, _sung("harukazega", 50))
    monkeypatch.setattr(align, "_models", lambda p, lang: ["mms-fa", "broken", "hubert-en"])
    monkeypatch.setattr(align, "installed", lambda m: True)
    monkeypatch.setitem(align.LENGTH, "broken", 0.3)

    def listen(rt, lang, p, mid, ctx, x=None):
        if mid == "broken":
            raise align.ModelFailed("no")
        return heard

    monkeypatch.setattr(align, "listen", listen)
    tokens = [
        {"start_ms": 1000, "end_ms": 1500, "kana": "しゅんぷう"},
        {"start_ms": 1500, "end_ms": 1700, "kana": "が"},
    ]
    p = {
        "input": "x",
        "lang": "ja",
        "lines": [{"tokens": tokens}],
        "choices": [{"line": 0, "tokens": [0, 1], "readings": ["しゅんぷう", "はるかぜ", "はる"]}],
    }
    got = align.readings(None, p, Ctx())["models"]
    assert [m["model"] for m in got] == ["mms-fa"] and got[0]["exact"]
    scores, fit = got[0]["scores"][0], got[0]["fit"][0]
    assert scores[1] > max(scores[0], scores[2]) + 10 and fit[1] > -0.1 > fit[0]
    with pytest.raises(align.InvalidInput):
        align.readings(None, p | {"lang": "zh"}, Ctx())


def test_each_line_says_which_voice_it_fits(monkeypatch):
    from kara_worker.context import Ctx
    from kara_worker.tasks import align

    # Both sing at once: one word in each voice, a mess in the common recording.
    heard = {"lead": _emission([], 200, 27), "one": _sung("haru", 50), "two": _sung("kaze", 55)}
    monkeypatch.setattr(align, "_models", lambda p, lang: ["mms-fa"])
    monkeypatch.setattr(align.audio, "load_mono", lambda f, sr: np.zeros(sr * 4, np.float32))
    monkeypatch.setattr(
        align, "activity", lambda rt, x: Activity(np.zeros(400), np.ones(400, bool), None)
    )
    monkeypatch.setattr(
        align,
        "listen",
        lambda rt, lang, p, mid, ctx, x=None: align.Heard(
            "mms-fa", "roman", _FakeNet.vocab, 0, None, False, heard[p["input"]]
        ),
    )
    line = lambda i, w, v: {
        "id": i,
        "text": w,
        "tokens": [w],
        "start_ms": 1000,
        "end_ms": 1500,
        "voice": v,
    }
    ask = lambda **kw: align.align(
        None,
        {
            "input": "lead",
            "lang": "en",
            "lines": [line("x", "haru", "a"), line("y", "kaze", "b")],
            **kw,
        },
        Ctx(),
    )["lines"]
    x, y = ask(pair=["one", "two"])
    assert x["fits"][0] > x["fits"][1] + 0.2 and y["fits"][1] > y["fits"][0] + 0.2
    assert all(abs(l["tokens"][0]["start_ms"] - t) <= 60 for l, t in ((x, 1000), (y, 1100)))
    assert "fits" not in ask()[0]


def test_the_stretch_around_a_word():
    from kara_worker.tasks.align import _window

    def tok(a, b, k):
        return {"start_ms": a, "end_ms": b, "kana": k}

    line = [
        tok(0, 100, "あ"),
        tok(5000, 5200, None),
        tok(5200, 5400, "い"),
        tok(5400, 5500, "う"),
        tok(5500, 5700, "え"),
        tok(5900, 6000, None),
    ]
    lines = [{"tokens": line}, {"tokens": [tok(9000, 9100, "お")]}]
    # Stops at a word whose sound is unknown, and at the words next to it.
    assert _window(lines, {"line": 0, "tokens": [3, 4]}) == ("い", "え", 5140, 5900)
    assert _window(lines, {"line": 1, "tokens": [0, 1]}) == ("", "", 8400, 9700)


def test_a_known_reading_beats_the_dictionary():
    v = _FakeNet.vocab
    assert ["".join(s) for s in text.symbols(["夜", "風"], "ja", "roman", v, ["よ", "かぜ"])] == [
        "yo",
        "kaze",
    ]
    assert text.symbols(["は"], "ja", "kana", {"わ": 1, "は": 2}, ["わ"]) == [["わ"]]


def test_the_same_recording_is_heard_once(tmp_path, monkeypatch):
    from kara_worker.context import Ctx
    from kara_worker.tasks import align

    calls = []

    class Net(_FakeNet):
        def emissions(self, x, ctx):
            calls.append(len(x))
            return np.zeros((10, 27), np.float32)

    monkeypatch.setattr(align, "on_aligner", lambda rt, lang, p, ctx, m, work, x: work(Net()))
    f = tmp_path / "a.flac"
    f.write_bytes(b"1")
    x = np.zeros(16000, np.float32)
    align.forget()
    for _ in range(2):
        align.listen(None, "en", {"input": str(f)}, "hubert-en", Ctx(), x)
    assert calls == [16000]
    f.write_bytes(b"12")
    align.listen(None, "en", {"input": str(f)}, "hubert-en", Ctx(), x)
    assert len(calls) == 2
    align.forget()
    assert not align._kept
