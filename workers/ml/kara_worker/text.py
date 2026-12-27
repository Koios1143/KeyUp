"""Turns lyric tokens into the symbols an alignment model knows.

Each token becomes a list of symbols; an empty list means the token has no sound
(punctuation), and [STAR] means it has a sound the model has no symbol for.
"""

from __future__ import annotations

import functools
import logging
import re
import threading
import unicodedata

STAR = "*"
log = logging.getLogger("kara.text")
_lock = threading.Lock()

_HAN = r"\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff\U00020000-\U0003134f々〇"
_KANA = r"\u3041-\u3096\u30a1-\u30faー"
_CJK = re.compile(f"[{_HAN}{_KANA}]")
_TOKENS = re.compile(
    rf"[{_HAN}](?:[ぁぃぅぇぉゃゅょゎァィゥェォャュョヮー](?![{_HAN}]))*"  # kana marks after a kanji stay with it
    rf"|[{_KANA}][ぁぃぅぇぉゃゅょゎァィゥェォャュョヮー]*"
    r"|[\uac00-\ud7a3]"
    rf"|[^\W{_HAN}{_KANA}\uac00-\ud7a3]+(?:['’\-][^\W{_HAN}{_KANA}\uac00-\ud7a3]+)*['’]?"
)


def has_cjk(s: str) -> bool:
    return bool(_CJK.search(s))


def is_voiced(s: str) -> bool:
    """Whether the text has anything to sing."""
    return any(c.isalnum() or c in "々〇ー" for c in s)


def tokenize(text: str) -> list[tuple[str, int, int]]:
    """Karaoke tokens with their character range: one per Han character, kana mora,
    Hangul syllable, or word in other scripts."""
    return [(m.group(), m.start(), m.end()) for m in _TOKENS.finditer(text)]


# -- Chinese -----------------------------------------------------------------


def _context(tokens: list[str]) -> tuple[str, list[int]]:
    """The joined line and the token index of each character."""
    text, own = "", []
    for i, t in enumerate(tokens):
        if text and not has_cjk(text[-1]) and not has_cjk(t[:1]):
            text += " "
            own.append(-1)
        text += t
        own += [i] * len(t)
    return text, own


def _latin(s: str) -> str:
    s = unicodedata.normalize(
        "NFKD",
        s.replace("ß", "ss")
        .replace("ø", "o")
        .replace("æ", "ae")
        .replace("œ", "oe")
        .replace("đ", "d")
        .replace("ł", "l"),
    )
    return re.sub(r"[^a-z']", "", s.lower().replace("’", "'"))


def _mandarin(text: str) -> list[str]:
    from pypinyin import Style, pinyin

    out: list[str] = []
    for part in re.findall(rf"[{_HAN}]+|[^{_HAN}]", text):  # phrase context disambiguates readings
        if re.match(rf"[{_HAN}]", part):
            r = [
                p[0].replace("ü", "u").replace("v", "u")
                for p in pinyin(part, style=Style.NORMAL, errors=lambda x: [""] * len(x))
            ]
            out += r if len(r) == len(part) else [""] * len(part)
        else:
            out.append("")
    return out


def _cantonese(text: str) -> list[str]:
    import ToJyutping

    out = []
    for ch, r in ToJyutping.get_jyutping_list(text):
        r = re.sub(r"\d", "", (r or "").split()[0]) if r else ""
        out += [r.replace("z", "dz").replace("c", "ts")] + [""] * (len(ch) - 1)
    return out


@functools.lru_cache(1)
def _taibun():
    from taibun import Converter

    return Converter(
        system="Tailo", dialect="south", format="strip", delimiter=" ", convert_non_cjk=False
    )


def _hokkien(text: str) -> list[str]:
    conv, out = _taibun(), []
    for part in re.findall(rf"[{_HAN}]+|[^{_HAN}]", text):
        if re.match(rf"[{_HAN}]", part):
            r = re.sub(r"[^a-zA-Z ]", " ", conv.get(part)).lower().split()
            out += (
                r
                if len(r) == len(part)
                else [(re.sub(r"[^a-z]", "", conv.get(c).lower())) for c in part]
            )
        else:
            out.append("")
    return out


# -- Korean ------------------------------------------------------------------

_LEAD = "g kk n d tt r m b pp s ss - j jj ch k t p h".split()
_VOWEL = "a ae ya yae eo e yeo ye o wa wae oe yo u wo we wi yu eu ui i".split()
_TAIL = ["", *"k k k n n n t l k m l l l p l m p p t t ng t t k t p t".split()]


def _hangul(tokens: list[str]) -> list[str]:
    """Revised-Romanisation-like spelling with consonant liaison onto a following vowel."""
    syl = [(i, ord(c) - 0xAC00) for i, t in enumerate(tokens) for c in t if "가" <= c <= "힣"]
    out = [""] * len(tokens)
    carry = ""
    for n, (i, k) in enumerate(syl):
        lead, vowel, tail = _LEAD[k // 588], _VOWEL[k % 588 // 28], k % 28
        onset = "" if lead == "-" else lead
        if not onset and carry:
            onset = carry
        carry = ""
        coda = _TAIL[tail]
        nxt = syl[n + 1] if n + 1 < len(syl) else None
        if nxt and nxt[1] // 588 == 11 and tail in _LIAISON and nxt[0] - i <= 1:
            coda, carry = "", _LIAISON[tail]
        out[i] += onset + vowel + coda
    return out


_LIAISON = {
    1: "g",
    2: "kk",
    4: "n",
    7: "d",
    8: "r",
    16: "m",
    17: "b",
    19: "s",
    20: "ss",
    22: "j",
    23: "ch",
    24: "k",
    25: "t",
    26: "p",
}


def jamo(s: str) -> str:
    return "".join(unicodedata.normalize("NFD", c) if "가" <= c <= "힣" else c for c in s)


# -- Japanese ----------------------------------------------------------------


@functools.lru_cache(1)
def _tagger():
    import fugashi

    return fugashi.Tagger()


def _hira(s: str) -> str:
    return "".join(chr(ord(c) - 0x60) if "ァ" <= c <= "ヶ" else c for c in s)


def kana(tokens: list[str]) -> list[str]:
    """Hiragana reading of each token, spread over the characters of a word."""
    text, own = _context(tokens)
    out = [""] * len(tokens)
    pos = 0
    with _lock:
        words = [
            (
                w.surface,
                getattr(w.feature, "kana", None),
                getattr(w.feature, "pron", None),
                getattr(w.feature, "pos1", ""),
            )
            for w in _tagger()(text)
        ]
    for surface, k, pron, pos1 in words:
        at = text.find(surface, pos)
        if at < 0:
            continue
        pos = at + len(surface)
        read = _hira(surface)
        if re.search(f"[{_HAN}]", surface):
            read = _hira(k) if k and k != "*" else ""
        elif pos1 == "助詞" and surface in ("は", "へ") and pron:
            read = _hira(pron)
        for i, part in zip(range(at, pos), _spread(_hira(surface), read)):
            if own[i] >= 0:
                out[own[i]] += part
    return out


def _spread(surface: str, read: str) -> list[str]:
    """Splits a reading over the characters: kana take themselves, kanji share the rest."""
    if surface == read:
        return list(read)
    groups = re.findall(r"[ぁ-ゖー]+|[^ぁ-ゖー]+", surface)
    rx = "".join(f"({re.escape(g)})" if re.match(r"[ぁ-ゖー]", g) else "(.+?)" for g in groups)
    m = re.fullmatch(rx, read)
    if not m:
        groups, parts = [surface], [read]
    else:
        parts = list(m.groups())
    out: list[str] = []
    for g, r in zip(groups, parts):
        if g == r:
            out += list(g)
            continue
        mora = re.findall(r".[ぁぃぅぇぉゃゅょゎー]*", r)
        n = len(g)
        cut = [round(i * len(mora) / n) for i in range(n + 1)]
        out += ["".join(mora[a:b]) for a, b in zip(cut, cut[1:])]
    return out


_KANA_ROMAN = {
    "あ": "a",
    "い": "i",
    "う": "u",
    "え": "e",
    "お": "o",
    "ん": "n",
    "を": "o",
    "ゔ": "v",
    "ー": "",
    "っ": "",
    "ぁ": "a",
    "ぃ": "i",
    "ぅ": "u",
    "ぇ": "e",
    "ぉ": "o",
    "ゃ": "ya",
    "ゅ": "yu",
    "ょ": "yo",
    "ゎ": "wa",
    "ゐ": "i",
    "ゑ": "e",
}
for _row, _c in {
    "かきくけこ": "k",
    "がぎぐげご": "g",
    "さしすせそ": "s",
    "ざじずぜぞ": "z",
    "たちつてと": "t",
    "だぢづでど": "d",
    "なにぬねの": "n",
    "はひふへほ": "h",
    "ばびぶべぼ": "b",
    "ぱぴぷぺぽ": "p",
    "まみむめも": "m",
    "らりるれろ": "r",
}.items():
    _KANA_ROMAN.update({k: _c + v for k, v in zip(_row, "aiueo")})
_KANA_ROMAN.update(
    {
        "や": "ya",
        "ゆ": "yu",
        "よ": "yo",
        "わ": "wa",
        "し": "shi",
        "ち": "chi",
        "つ": "tsu",
        "ふ": "fu",
        "じ": "ji",
        "ぢ": "ji",
        "づ": "zu",
    }
)


def kana_roman(s: str) -> str:
    out = ""
    for i, c in enumerate(s):
        r = _KANA_ROMAN.get(c, "")
        if c in "ゃゅょ" and out.endswith("i"):
            out = out[:-1]
            r = r[1:] if out.endswith(("sh", "ch", "j")) else r
        elif c in "ぁぃぅぇぉ" and out[-1:] in ("u", "o", "e", "i"):
            out = out[:-1]
        out += r
    return out


# -- numbers -----------------------------------------------------------------

_ONES = "zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen".split()
_TENS = "- - twenty thirty forty fifty sixty seventy eighty ninety".split()


def _english_number(n: int) -> str:
    if n < 20:
        return _ONES[n]
    if n < 100:
        return _TENS[n // 10] + (_ONES[n % 10] if n % 10 else "")
    if 1100 <= n < 2100 and n % 1000 >= 10:
        return _english_number(n // 100) + _english_number(n % 100)
    for size, name in ((1_000_000, "million"), (1000, "thousand"), (100, "hundred")):
        if n >= size:
            return (
                _english_number(n // size) + name + (_english_number(n % size) if n % size else "")
            )
    return ""


def _han_number(n: int, zero: str = "零") -> str:
    if n == 0:
        return zero
    d, out = "零一二三四五六七八九", ""
    for size, name in ((10_000, "万"), (1000, "千"), (100, "百"), (10, "十")):
        if n >= size:
            q, n = divmod(n, size)
            out += ("" if q == 1 and size <= 10 else _han_number(q)) + name
    return out + (d[n] if n else "")


def _read_numbers(tokens: list[str], lang: str) -> list[str]:
    """Digits as words of the language; readings then come from the same path as other text."""

    def say(m: re.Match) -> str:
        n = int(m.group())
        if n > 99_999_999:
            return m.group()
        return _han_number(n) if lang in ("zh", "yue", "nan", "ja", "ko") else _english_number(n)

    return [re.sub(r"\d+", say, t) if re.search(r"\d", t) else t for t in tokens]


_KO_HAN = dict(zip("零一二三四五六七八九十百千万", "영일이삼사오육칠팔구십백천만"))


# -- public ------------------------------------------------------------------


def romanise(tokens: list[str], lang: str) -> list[str]:
    """Lower-case a-z spelling of how each token sounds."""
    tokens = [unicodedata.normalize("NFKC", t) for t in tokens]
    spoken = _read_numbers(tokens, lang)
    if lang == "ko":
        spoken = [
            "".join(_KO_HAN.get(c, c) for c in s) if s != t else s for s, t in zip(spoken, tokens)
        ]
    text, own = _context(spoken)
    out = [""] * len(spoken)
    if re.search(f"[{_HAN}]", text) and lang != "ja":
        read = {"yue": _cantonese, "nan": _hokkien}.get(lang, _mandarin)(text)
        for i, r in enumerate(read):
            if r and own[i] >= 0:
                out[own[i]] += r
    if re.search(f"[{_KANA}]", text) or (lang == "ja" and has_cjk(text)):
        for i, k in enumerate(kana(spoken)):
            if not out[i]:
                out[i] = kana_roman(k)
    if re.search("[가-힣]", text):
        out = [a or b for a, b in zip(out, _hangul(spoken))]
    for i, t in enumerate(spoken):
        if not out[i] and not has_cjk(t):
            out[i] = _latin(t)
    return out


def symbols(
    tokens: list[str],
    lang: str,
    style: str,
    vocab: dict[str, int],
    sung: list[str | None] | None = None,
) -> list[list[str]]:
    """style: roman (a-z), upper (A-Z), kana (Japanese wav2vec2), lyrics (w2v-bert-lyrics).
    sung: hiragana of the tokens whose reading is known better than from the dictionary."""
    sung = sung or [None] * len(tokens)
    if style in ("roman", "upper"):
        sounds = [s if k is None else kana_roman(k) for s, k in zip(romanise(tokens, lang), sung)]
        if style == "upper":
            sounds = [s.upper() for s in sounds]
        sym = [[c for c in s if c in vocab] for s in sounds]
    elif style == "kana":
        latin = romanise(tokens, "en")
        sym = []
        for t, k, r in zip(
            tokens,
            [k if s is None else s for k, s in zip(kana(_read_numbers(tokens, "ja")), sung)],
            latin,
        ):
            # Text as written is what this model learned; the reading is the fallback.
            own = [c for c in unicodedata.normalize("NFKC", t) if c in vocab and has_cjk(c)]
            sym.append(
                [c for c in k if c in vocab] or own or [c.upper() for c in r if c.upper() in vocab]
            )
    else:
        spoken = (
            _read_numbers([unicodedata.normalize("NFKC", t).lower() for t in tokens], lang)
            if lang == "en"
            else [unicodedata.normalize("NFKC", t).lower() for t in tokens]
        )
        reading = kana(spoken) if lang == "ja" else romanise(spoken, lang)
        sym = []
        for t, r in zip(spoken, reading):
            chars = [c for c in jamo(t.replace("’", "'")) if c not in "|'" or c in "'"]
            known = [c for c in chars if c in vocab]
            if (
                len(known) < sum(c.isalnum() for c in chars) and r
            ):  # rare Han characters: use the sound
                known = [c for c in r if c in vocab]
            sym.append(known)
    return [
        s or ([STAR] if is_voiced(t) and t.strip("っッー") else []) for s, t in zip(sym, tokens)
    ]
