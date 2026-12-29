import pytest

import numpy as np
from kara_worker import text as T
from kara_worker.tasks.detect import vote
from kara_worker.tasks.transcribe import Heard, implausible, shorten_loops

AZ = {c: i for i, c in enumerate("abcdefghijklmnopqrstuvwxyz'")}


def sound(s, lang, style="roman", vocab=AZ):
    toks = [t for t, _, _ in T.tokenize(s)]
    return {t: "".join(x) for t, x in zip(toks, T.symbols(toks, lang, style, vocab))}


def test_tokenize():
    assert [t for t, _, _ in T.tokenize("I don't 知道，ちょっと 사랑해!")] == [
        "I",
        "don't",
        "知",
        "道",
        "ちょ",
        "っ",
        "と",
        "사",
        "랑",
        "해",
    ]
    s = "a, b。c"
    assert all(s[i:j] == t for t, i, j in T.tokenize(s))


@pytest.mark.parametrize(
    "s,lang,want",
    [
        ("银行", "zh", ["yin", "hang"]),
        ("旅行", "zh", ["lu", "xing"]),
        ("銀行", "yue", ["ngan", "hong"]),
        ("春風", "nan", ["tshun", "hong"]),
        ("東京へ", "ja", ["tou", "kyou", "e"]),
        ("값이", "ko", ["gap", "i"]),
        ("별이", "ko", ["byeo", "ri"]),
        ("25 déjà", "en", ["twentyfive", "deja"]),
        ("100次", "zh", ["yibai", "ci"]),
    ],
)
def test_romanise(s, lang, want):
    assert list(sound(s, lang).values()) == want


def test_symbols_for_marks_and_unknown():
    assert T.symbols(["♪", "!"], "en", "roman", AZ) == [[], []]
    assert T.symbols(["Привет"], "en", "roman", AZ) == [[T.STAR]]
    assert T.symbols(["っ", "た"], "ja", "roman", AZ) == [[], ["t", "a"]]


def test_filters():
    assert implausible(Heard("ご視聴ありがとうございました", 0.99), 3000) == "known invention"
    assert implausible(Heard("", 0.9), 3000) == "empty"
    assert implausible(Heard("la " * 60, 0.9), 2000) == "too many words for the time"
    assert implausible(Heard("天黑黑", 0.1), 3000) == "low confidence"
    assert implausible(Heard("la la la la", 0.9), 3000) is None
    assert shorten_loops("a" + "na" * 40) == "a" + "na" * 4
    assert shorten_loops("na na na na") == "na na na na"


def test_vote():
    assert vote([("ja", 6), ("en", 7)])[0] == "ja"
    assert vote([("ja", 1), ("en", 9)])[0] == "en"
    assert vote([]) == ("other", 0.0)


def test_language_follows_the_script_not_the_label():
    from kara_worker.tasks.asr import written_in

    assert written_in("さくらの花が", "en") == "ja"
    assert written_in("사랑해요 baby", "en") == "ko"
    assert written_in("今天天氣很好", "en") == "zh"
    assert written_in("今天天氣很好", "yue") == "yue"
    assert written_in("hello my friend", "en") == "en"
    assert written_in("oh yeah さ come on baby tonight", "en") == "en"
    assert written_in("", None) is None


def test_language_from_a_speech_model(monkeypatch):
    """The model is called the way that transcription calls it."""
    from kara_worker.context import Ctx
    from kara_worker.tasks import asr, detect

    class Net:
        def __call__(self, clips, lang, ctx):
            return [asr.Heard("", 0.9, "ja", False) for _ in clips]

    monkeypatch.setattr(detect.audio, "load_mono", lambda *_: np.zeros(detect.SR * 4, np.float32))
    monkeypatch.setattr(detect, "activity", lambda *_: None)
    monkeypatch.setattr(detect, "phrases", lambda *_, **__: [(0, 2000), (2000, 4000)])
    monkeypatch.setattr(detect, "resolve", lambda *_: "qwen3-asr-1.7b")
    monkeypatch.setattr(detect, "on_asr", lambda rt, m, p, ctx, work: work(Net()))
    assert detect.detect_language(None, {"input": "x"}, Ctx())["lang"] == "ja"
