"""Rebuilds the embedded reading tables in ../data (zlib-compressed TSV).

Usage: python -I build_data.py <dir with source files> <out dir>
Sources (all permissive, see NOTICE.md):
  pinyin.txt            mozillazg/pinyin-data          MIT
  phrase_pinyin.txt     mozillazg/phrase-pinyin-data   MIT
  jyut6ping3.chars.dict.yaml, jyut6ping3.words.dict.yaml   rime/rime-cantonese  CC-BY-4.0
  ChhoeTaigi_iTaigiHoataiTuichiautian.csv              iTaigi (ChhoeTaigi)     CC0-1.0
  Unihan_Readings.txt   Unicode Character Database     Unicode-3.0
"""

import collections
import csv
import os
import re
import sys
import unicodedata
import zlib

src, out = sys.argv[1], sys.argv[2]


def lines(name):
    with open(os.path.join(src, name), encoding="utf-8-sig") as f:
        yield from (l.rstrip("\r\n") for l in f)


def write(name, rows):
    data = "\n".join("\t".join(r) for r in rows).encode("utf-8")
    z = zlib.compress(data, 9)
    with open(os.path.join(out, name), "wb") as f:
        f.write(z)
    print(name, len(rows), "rows", len(data), "->", len(z))


def han(c):
    return (
        0x3400 <= ord(c) <= 0x9FFF
        or 0xF900 <= ord(c) <= 0xFAFF
        or 0x20000 <= ord(c) <= 0x3FFFF
        or c in "〇々"
    )


# --- Mandarin
rows = []
for l in lines("pinyin.txt"):
    m = re.match(r"U\+([0-9A-F]+): (\S+)", l)
    if m:
        rows.append((chr(int(m[1], 16)), ",".join(m[2].split(",")[:4])))
for l in lines("phrase_pinyin.txt"):
    if l.startswith("#") or ": " not in l:
        continue
    w, r = l.split("#")[0].strip().split(": ", 1)
    if 2 <= len(w) <= 8 and all(map(han, w)) and len(r.split()) == len(w):
        rows.append((w, " ".join(r.split())))
write("zh.bin", rows)

# --- Cantonese. Character readings are ordered by rime weight (no weight = primary).
chars = collections.OrderedDict()
for l in lines("jyut6ping3.chars.dict.yaml"):
    p = l.split("\t")
    if len(p) >= 2 and len(p[0]) == 1:
        w = float(p[2].rstrip("%")) if len(p) > 2 and p[2] else 100.0
        chars.setdefault(p[0], []).append((-w, len(chars.get(p[0], [])), p[1]))
rows = [(c, ",".join(r for *_, r in sorted(v)[:4])) for c, v in chars.items()]
primary = {c: r.split(",")[0] for c, r in rows}
seen = {}
for l in lines("jyut6ping3.words.dict.yaml"):
    p = l.split("\t")
    if (
        len(p) >= 2
        and 2 <= len(p[0]) <= 6
        and all(map(han, p[0]))
        and len(p[1].split()) == len(p[0])
    ):
        score = sum(primary.get(c) == r for c, r in zip(p[0], p[1].split()))
        if p[0] not in seen or score > seen[p[0]][0]:
            seen[p[0]] = (score, p[1])
# Phrases that agree with the per-character defaults carry no information.
rows += [(w, r) for w, (_, r) in seen.items() if r.split() != [primary.get(c) for c in w]]
write("yue.bin", rows)

# --- Taiwanese Hokkien (Tai-lo)
votes, phrases = collections.defaultdict(collections.Counter), {}
with open(
    os.path.join(src, "ChhoeTaigi_iTaigiHoataiTuichiautian.csv"), encoding="utf-8-sig", newline=""
) as f:
    for r in csv.DictReader(f):
        for w, k in zip(
            re.split(r"[/、,]", r["HanLoTaibunKip"]), re.split(r"[/、,]", r["KipUnicode"])
        ):
            w = w.strip()
            syl = [
                s for s in re.split(r"[-\s]+", unicodedata.normalize("NFC", k.strip().lower())) if s
            ]
            if w and all(map(han, w)) and len(syl) == len(w):
                for c, s in zip(w, syl):
                    votes[c][s] += 1
                if len(w) > 1:
                    phrases.setdefault(w, " ".join(syl))
rows = [(c, ",".join(s for s, _ in v.most_common(3))) for c, v in votes.items()]
best = {c: v.most_common(1)[0][0] for c, v in votes.items()}
rows += [(w, r) for w, r in phrases.items() if len(w) <= 6 and r.split() != [best[c] for c in w]]
write("nan.bin", rows)

# --- Japanese per-kanji readings, used only to split compound readings per kanji
KANA = {}


def romaji_to_hira(s):
    table = {}
    for cons, vals in {
        "": "あいうえお",
        "K": "かきくけこ",
        "G": "がぎぐげご",
        "S": "さしすせそ",
        "Z": "ざじずぜぞ",
        "T": "たちつてと",
        "D": "だぢづでど",
        "N": "なにぬねの",
        "H": "はひふへほ",
        "B": "ばびぶべぼ",
        "P": "ぱぴぷぺぽ",
        "M": "まみむめも",
        "R": "らりるれろ",
    }.items():
        for v, k in zip("AIUEO", vals):
            table[cons + v] = k
    table.update(
        {
            "SHI": "し",
            "CHI": "ち",
            "TSU": "つ",
            "FU": "ふ",
            "JI": "じ",
            "YA": "や",
            "YU": "ゆ",
            "YO": "よ",
            "WA": "わ",
            "WO": "を",
            "WI": "い",
            "WE": "え",
        }
    )
    for c, k in {
        "KY": "き",
        "GY": "ぎ",
        "SH": "し",
        "J": "じ",
        "CH": "ち",
        "NY": "に",
        "HY": "ひ",
        "BY": "び",
        "PY": "ぴ",
        "MY": "み",
        "RY": "り",
    }.items():
        for v, y in {"A": "ゃ", "U": "ゅ", "O": "ょ"}.items():
            table[c + v] = k + y
    o, i = "", 0
    while i < len(s):
        for n in (3, 2, 1):
            if s[i : i + n] in table and len(s[i : i + n]) == n:
                o += table[s[i : i + n]]
                i += n
                break
        else:
            if s[i] == "N":
                o += "ん"
                i += 1
            elif i + 1 < len(s) and (s[i] == s[i + 1] or s[i : i + 2] == "TC"):
                o += "っ"
                i += 1
            else:
                return None
    return o


def to_hira(s):
    return "".join(chr(ord(c) - 0x60) if 0x30A1 <= ord(c) <= 0x30F6 else c for c in s)


read = collections.defaultdict(list)
for l in lines("Unihan_Readings.txt"):
    p = l.split("\t")
    if len(p) == 3 and p[1] in ("kJapanese", "kJapaneseOn", "kJapaneseKun"):
        c = chr(int(p[0][2:], 16))
        for r in p[2].split():
            h = to_hira(r) if p[1] == "kJapanese" else romaji_to_hira(r)
            if h and h not in read[c]:
                read[c].append(h)
write("ja.bin", [(c, ",".join(v)) for c, v in read.items()])
