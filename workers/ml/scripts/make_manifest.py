"""Regenerate models.json.

    uv run python scripts/make_manifest.py [--update]

Pins every Hugging Face file to a commit (--update moves to the newest one), and fills in sizes and SHA-256. Small
files have no published SHA-256, so they are fetched once to compute it.
Edit MODELS / DEFAULTS here, never models.json by hand.
"""

from __future__ import annotations

import hashlib
import json
import ssl
import sys
import urllib.request
from pathlib import Path

import truststore

OUT = Path(__file__).resolve().parents[1] / "models.json"
UA = {"User-Agent": "karaoke/0.1"}
HF = "https://huggingface.co"
TLS = truststore.SSLContext(ssl.PROTOCOL_TLS_CLIENT)  # the operating system's verifier
HF_CFG = ["config.json", "preprocessor_config.json", "vocab.json"]
QWEN = [
    "chat_template.jinja",
    "config.json",
    "generation_config.json",
    "model.safetensors",
    "processor_config.json",
    "tokenizer.json",
    "tokenizer_config.json",
]
COHERE = [
    "alignment_tokenizer/tokenizer.json",
    "alignment_tokenizer/tokenizer_config.json",
    *QWEN,
    "special_tokens_map.json",
]
WHISPER = [
    "added_tokens.json",
    "config.json",
    "generation_config.json",
    "merges.txt",
    "model.safetensors",
    "normalizer.json",
    "preprocessor_config.json",
    "special_tokens_map.json",
    "tokenizer.json",
    "tokenizer_config.json",
    "vocab.json",
]


def m(
    id, name, tasks, tier, family, repo, files, vram, ram, license, commercial, homepage=None, **kw
):
    return dict(
        id=id,
        name=name,
        tasks=tasks,
        tier=tier,
        family=family,
        repo=repo,
        want=files,
        vram_mb=vram,
        ram_mb=ram,
        license=license,
        commercial_use=commercial,
        homepage=homepage or f"{HF}/{repo}",
        **kw,
    )


GAME = "https://github.com/openvpi/GAME/releases/download/v1.0.3/"
GAME_FILES = [
    "config.json",
    "encoder.onnx",
    "segmenter.onnx",
    "estimator.onnx",
    "dur2bd.onnx",
    "bd2dur.onnx",
]
ALL_ASR = ["asr.zh", "asr.yue", "asr.nan", "asr.ja", "asr.ko", "asr.en", "asr.other"]

MODELS = [
    # -- separation ---------------------------------------------------------
    m(
        "bs-roformer-leap-xe",
        "BS-RoFormer Leap Xe (vocals)",
        ["separation"],
        "max",
        "separation",
        "pcunwa/BS-Roformer-Leap",
        ["Xe/bs_leap_xe_voc.ckpt"],
        2400,
        3000,
        "unspecified",
        False,
        notice="The author publishes no licence, so commercial use needs the author's permission. The user downloads it.",
    ),
    m(
        "mel-roformer-kim",
        "Mel-Band RoFormer (Kim)",
        ["separation"],
        "standard",
        "separation",
        "KimberleyJSN/melbandroformer",
        ["MelBandRoformer.ckpt"],
        3500,
        3000,
        "MIT",
        True,
    ),
    m(
        "bs-roformer-karaoke-anvuew",
        "BS-RoFormer Karaoke (lead / backing)",
        ["separation.karaoke"],
        "standard",
        "separation",
        "anvuew/karaoke_bs_roformer",
        ["karaoke_bs_roformer_anvuew.ckpt"],
        2400,
        3000,
        "GPL-3.0",
        True,
        notice="Weights are GPL-3.0 and are only loaded as data. Do not bundle them with the application.",
    ),
    m(
        "bs-roformer-duet-sucial",
        "BS-RoFormer Duet (male / female)",
        ["separation.voices"],
        "standard",
        "separation",
        "Sucial/Chorus_Male_Female_BS_Roformer",
        ["model_chorus_bs_roformer_ep_267_sdr_24.1275.ckpt"],
        1400,
        3000,
        "CC-BY-NC-SA-4.0",
        False,
    ),
    m(
        "melband-roformer-duet",
        "MelBand RoFormer Duet",
        ["separation.duet"],
        "standard",
        "separation",
        "DryPaintMan/MelBandRoformer-Duet",
        ["model_mel_band_roformer_ep_0_sdr_7.9319_fixed.ckpt"],
        1700,
        3000,
        "unspecified",
        False,
        notice="The author publishes no licence, so commercial use needs the author's permission. The user downloads it.",
    ),
    # -- recognition --------------------------------------------------------
    m(
        "firered-asr2-aed",
        "FireRedASR2-AED",
        ["asr.zh", "asr.nan", "asr.yue"],
        "max",
        "firered",
        "FireRedTeam/FireRedASR2-AED",
        ["cmvn.ark", "dict.txt", "model.pth.tar"],
        4100,
        6000,
        "Apache-2.0",
        True,
        "https://github.com/FireRedTeam/FireRedASR2S",
    ),
    m(
        "qwen3-asr-1.7b",
        "Qwen3-ASR 1.7B",
        ["asr.yue", "asr.ja", "asr.ko", "asr.zh", "asr.nan", "asr.en", "asr.other", "lid"],
        "max",
        "qwen",
        "Qwen/Qwen3-ASR-1.7B-hf",
        QWEN,
        6100,
        5000,
        "Apache-2.0",
        True,
        vram_min_mb=4300,
    ),
    m(
        "qwen3-asr-0.6b",
        "Qwen3-ASR 0.6B",
        [*ALL_ASR, "lid"],
        "light",
        "qwen",
        "Qwen/Qwen3-ASR-0.6B-hf",
        QWEN,
        2500,
        3000,
        "Apache-2.0",
        True,
    ),
    m(
        "cohere-transcribe-2",
        "Cohere Transcribe 2",
        ["asr.en", "asr.ja", "asr.ko", "asr.zh"],
        "max",
        "cohere",
        "CohereLabs/cohere-transcribe-2.0",
        COHERE,
        5900,
        5000,
        "Apache-2.0",
        True,
        vram_min_mb=4800,
    ),
    m(
        "cohere-transcribe-2-nano",
        "Cohere Transcribe 2 Nano",
        ["asr.en", "asr.ja", "asr.ko", "asr.zh"],
        "standard",
        "cohere",
        "CohereLabs/cohere-transcribe-2.0-nano",
        COHERE,
        1800,
        2000,
        "Apache-2.0",
        True,
    ),
    m(
        "whisper-large-v3",
        "Whisper large-v3",
        [*ALL_ASR, "lid"],
        "max",
        "whisper",
        "openai/whisper-large-v3",
        WHISPER,
        4500,
        4000,
        "Apache-2.0",
        True,
    ),
    # -- alignment ----------------------------------------------------------
    m(
        "mms-fa",
        "MMS forced aligner (300M)",
        ["align.zh", "align.yue", "align.nan", "align.ko", "align.ja", "align.en", "align.other"],
        "standard",
        "ctc",
        "MahmoudAshraf/mms-300m-1130-forced-aligner",
        [*HF_CFG, "model.safetensors"],
        1500,
        2500,
        "CC-BY-NC-4.0",
        False,
    ),
    m(
        "wav2vec2-ja",
        "wav2vec2 XLSR-53 Japanese",
        ["align.ja"],
        "standard",
        "ctc",
        "jonatasgrosman/wav2vec2-large-xlsr-53-japanese",
        [*HF_CFG, "pytorch_model.bin"],
        1500,
        2500,
        "Apache-2.0",
        True,
    ),
    m(
        "hubert-en",
        "HuBERT large (LS-960)",
        ["align.en"],
        "standard",
        "ctc",
        "facebook/hubert-large-ls960-ft",
        [*HF_CFG, "pytorch_model.bin"],
        1500,
        2500,
        "Apache-2.0",
        True,
    ),
    m(
        "w2v-bert-lyrics",
        "w2v-BERT 2.0 music lyrics CTC",
        ["align.zh", "align.yue", "align.nan", "align.ko", "align.ja", "align.en", "align.other"],
        "standard",
        "ctc",
        "mrfakename/w2v-bert-2.0-music-lyrics-ctc",
        [*HF_CFG, "aux_heads.safetensors", "model.safetensors"],
        1700,
        3500,
        "MIT",
        True,
    ),
    # -- melody -------------------------------------------------------------
    m(
        "rmvpe",
        "RMVPE",
        ["f0"],
        "light",
        "melody",
        "lj1995/VoiceConversionWebUI",
        ["rmvpe.pt"],
        1500,
        1500,
        "MIT",
        True,
        "https://huggingface.co/lj1995/VoiceConversionWebUI",
    ),
    dict(
        id="game-1.0.3-large",
        name="GAME 1.0.3 large",
        tasks=["notes"],
        tier="max",
        family="melody",
        vram_mb=2900,
        ram_mb=2500,
        license="MIT",
        commercial_use=True,
        homepage="https://github.com/openvpi/GAME",
        urls=[(GAME + "GAME-1.0.3-large-onnx.zip", GAME_FILES)],
    ),
    dict(
        id="game-1.0.3-medium",
        name="GAME 1.0.3 medium",
        tasks=["notes"],
        tier="standard",
        family="melody",
        vram_mb=1800,
        ram_mb=1500,
        license="MIT",
        commercial_use=True,
        homepage="https://github.com/openvpi/GAME",
        urls=[(GAME + "GAME-1.0.3-medium-onnx.zip", GAME_FILES)],
    ),
    dict(
        id="game-1.0.3-small",
        name="GAME 1.0.3 small",
        tasks=["notes"],
        tier="light",
        family="melody",
        vram_mb=1500,
        ram_mb=800,
        license="MIT",
        commercial_use=True,
        homepage="https://github.com/openvpi/GAME",
        urls=[(GAME + "GAME-1.0.3-small-onnx.zip", GAME_FILES)],
    ),
    dict(
        id="beat-this",
        name="Beat This! (final0)",
        tasks=["beats"],
        tier="light",
        family="melody",
        vram_mb=800,
        ram_mb=800,
        license="MIT",
        commercial_use=True,
        homepage="https://github.com/CPJKU/beat_this",
        urls=[("https://cloud.cp.jku.at/public.php/dav/files/7ik4RrBKTS273gp/final0.ckpt", None)],
    ),
    # -- helpers ------------------------------------------------------------
    m(
        "firered-vad",
        "FireRedVAD (speech / singing / music)",
        ["vad"],
        "light",
        "vad",
        "FireRedTeam/FireRedVAD",
        ["AED/cmvn.ark", "AED/model.pth.tar"],
        0,
        200,
        "Apache-2.0",
        True,
    ),
    m(
        "firered-lid",
        "FireRedLID",
        ["lid"],
        "max",
        "firered",
        "FireRedTeam/FireRedLID",
        ["cmvn.ark", "dict.txt", "model.pth.tar"],
        2000,
        4500,
        "Apache-2.0",
        True,
    ),
]


def _tier(sep, notes, asr, lid):
    d = {"separation": sep, "separation.karaoke": "bs-roformer-karaoke-anvuew", **asr}
    d |= {
        "align.zh": "mms-fa",
        "align.yue": "mms-fa",
        "align.nan": "mms-fa",
        "align.ko": "mms-fa",
        "align.ja": "mms-fa",
        "align.en": "w2v-bert-lyrics",
        "align.other": "mms-fa",
    }
    return d | {
        "f0": "rmvpe",
        "notes": notes,
        "beats": "beat-this",
        "vad": "firered-vad",
        "lid": lid,
    }


# Too slow without a GPU, and most songs have one singer.
VOICES = {
    "separation.voices": "bs-roformer-duet-sucial",
    "separation.duet": "melband-roformer-duet",
}


def _asr(zh, nan, asia, en, other):
    return {
        "asr.zh": zh,
        "asr.nan": nan,
        "asr.yue": asia,
        "asr.ja": asia,
        "asr.ko": asia,
        "asr.en": en,
        "asr.other": other,
    }


DEFAULTS = {
    "max": _tier(
        "bs-roformer-leap-xe",
        "game-1.0.3-large",
        _asr(
            "qwen3-asr-1.7b",
            "firered-asr2-aed",
            "qwen3-asr-1.7b",
            "cohere-transcribe-2",
            "qwen3-asr-1.7b",
        ),
        "firered-lid",
    )
    | VOICES,
    "standard": _tier(
        "mel-roformer-kim",
        "game-1.0.3-medium",
        _asr(
            "qwen3-asr-0.6b",
            "qwen3-asr-0.6b",
            "qwen3-asr-0.6b",
            "cohere-transcribe-2-nano",
            "qwen3-asr-0.6b",
        ),
        "qwen3-asr-0.6b",
    )
    | VOICES,
    "light": _tier(
        "mel-roformer-kim",
        "game-1.0.3-small",
        _asr(
            "qwen3-asr-0.6b", "qwen3-asr-0.6b", "qwen3-asr-0.6b", "qwen3-asr-0.6b", "qwen3-asr-0.6b"
        ),
        "qwen3-asr-0.6b",
    ),
    "commercial": {
        "separation": "mel-roformer-kim",
        "align.zh": "w2v-bert-lyrics",
        "align.ja": "w2v-bert-lyrics",
        "align.yue": "w2v-bert-lyrics",
        "align.nan": "w2v-bert-lyrics",
        "align.ko": "w2v-bert-lyrics",
        "align.other": "w2v-bert-lyrics",
    },
}

# Installed next to the default aligner, these make alignment take the median of three models.
SECOND_OPINIONS = {
    "align.ja": ["w2v-bert-lyrics", "wav2vec2-ja"],
    "align.en": ["hubert-en", "mms-fa"],
    **{f"align.{k}": ["w2v-bert-lyrics"] for k in ("zh", "yue", "nan", "ko", "other")},
}

# Did better on the only Cantonese song in the benchmark, which is weak evidence for 4.7 GB.
IF_INSTALLED = {"asr.yue": ["firered-asr2-aed"]}

ABOUT = [
    "Read by both the Rust server and the Python worker. Generated by scripts/make_manifest.py.",
    "defaults[tier][task] is the model id for a task. Tiers are max, standard and light. 'commercial' only lists what to override when every model must allow commercial use.",
    "second_opinions[task] are optional further models for tier max. The worker uses them by itself when they are installed.",
    "if_installed[task] are models that are better than the default of tier max, but not worth a download of their own. The server uses them when they are installed.",
    "A model lives in <models>/<id>/. Each file goes to <models>/<id>/<path>.",
    "files[].sha256 and bytes describe the download. If files[].extract is 'zip', unpack it into <models>/<id>/ (drop a single top-level folder), check that every file in 'provides' exists, then delete the archive.",
    "A model is ready when every file (or every 'provides' file) exists with the listed size.",
    "vram_mb is the VRAM used at full speed, including working memory. 0 means it runs on the CPU. ram_mb is the same for CPU use.",
    "vram_min_mb, where given, is measured with the smallest batches. A task starts when this much is free and sizes its batches to fit.",
    "Only one family is kept in memory at a time.",
    "A mirror replaces the 'https://huggingface.co' prefix of a URL.",
]


def get(url):
    return urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=120, context=TLS)


def sha(url):
    h, n = hashlib.sha256(), 0
    with get(url) as r:
        while b := r.read(1 << 20):
            h.update(b)
            n += len(b)
    return h.hexdigest(), n


def main():
    old, pinned = {}, {}
    if OUT.exists():
        for x in json.loads(OUT.read_text("utf-8"))["models"]:
            if "revision" in x and "--update" not in sys.argv:
                pinned[x["repo"]] = f"/revision/{x['revision']}"
            for f in x["files"]:
                old[f["url"]] = f
    api, out = {}, []
    for x in MODELS:
        x = dict(x)
        files = []
        if repo := x.pop("repo", None):
            if repo not in api:
                api[repo] = json.load(
                    get(f"{HF}/api/models/{repo}{pinned.get(repo, '')}?blobs=true")
                )
            info = api[repo]
            sizes = {s["rfilename"]: s for s in info["siblings"]}
            for p in x.pop("want"):
                s, url = sizes[p], f"{HF}/{repo}/resolve/{info['sha']}/{p}"
                digest = (
                    (s.get("lfs") or {}).get("sha256")
                    or (old.get(url) or {}).get("sha256")
                    or sha(url)[0]
                )
                files.append(dict(path=p, url=url, bytes=s["size"], sha256=digest))
            x["repo"], x["revision"] = repo, info["sha"]
        for url, provides in x.pop("urls", []):
            f = old.get(url)
            digest, n = (f["sha256"], f["bytes"]) if f else sha(url)
            files.append(
                dict(
                    path=url.rsplit("/", 1)[1],
                    url=url,
                    bytes=n,
                    sha256=digest,
                    **({"extract": "zip", "provides": provides} if provides else {}),
                )
            )
        order = [
            "id",
            "name",
            "tasks",
            "tier",
            "family",
            "bytes",
            "vram_mb",
            "vram_min_mb",
            "ram_mb",
            "license",
            "commercial_use",
            "notice",
            "homepage",
            "repo",
            "revision",
            "files",
        ]
        x |= dict(files=files, bytes=sum(f["bytes"] for f in files))
        out.append({k: x[k] for k in order if k in x})
        print(x["id"], x["bytes"], file=sys.stderr)
    OUT.write_text(
        json.dumps(
            dict(
                version=1,
                about=ABOUT,
                defaults=DEFAULTS,
                if_installed=IF_INSTALLED,
                second_opinions=SECOND_OPINIONS,
                models=out,
            ),
            ensure_ascii=False,
            indent=2,
        )
        + "\n",
        "utf-8",
        newline="\n",
    )


if __name__ == "__main__":
    main()
