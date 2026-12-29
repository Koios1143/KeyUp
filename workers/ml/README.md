# kara-worker

Python process that does the machine learning for the karaoke server: separation, lyrics recognition, lyrics alignment, melody, beats and language detection. The Rust server starts it and talks JSON Lines over stdin/stdout (docs/CONTRACTS.md, section 5). Only the protocol is written to stdout; logs go to stderr.

## Run

```
uv sync --frozen --no-dev --link-mode copy
uv run python -m kara_worker                      # protocol mode
uv run python -m kara_worker.cli --help           # for people
uv run python -m kara_worker.cli models           # list; add ids to download
uv run python -m kara_worker.cli separate song.flac out/
uv run python -m kara_worker.cli transcribe out/lead.flac --lang ja
uv run python -m kara_worker.cli align out/lead.flac lyrics.lrc --lang ja
uv run python -m kara_worker.cli melody out/lead.flac --mix song.flac
```

| Variable | Meaning |
|---|---|
| `KARAOKE_MODELS` | model folder (default `<KARAOKE_DATA>/models`) |
| `KARAOKE_FFMPEG` | ffmpeg program, needed only for containers libsndfile cannot read |
| `KARAOKE_VRAM_RESERVE_MB` | VRAM left for other programs, default 768 |
| `KARAOKE_THREADS` | CPU threads |
| `CUDA_VISIBLE_DEVICES=-1` | keeps off an NVIDIA GPU |
| `KARAOKE_MPS=0` | keeps off the GPU of a Mac |
| `PYTORCH_ENABLE_MPS_FALLBACK` | set to 1 on a Mac if it is not set: single operations that Metal lacks run on the CPU |

## Methods

`probe`, `ensure_models`, `separate`, `transcribe`, `align`, `melody`, `detect_language`, `unload`, `cancel` as in the contract. Additions:

- Every task also takes `device` (`auto`, `cuda`, `mps`, `cpu`), `wait_vram_s` and `tier` (`max`, `standard`, `light`, `commercial`; used when no model id is given).
- `separate` returns `no_lead: true` when the lead/backing model puts most of the voice into backing. `lead` is then the whole vocal track and `backing` is silent. This happens with choirs, but also with some solo singers, so it does not mean that there is nobody to score. If a model finds no vocals although a voice is audible, another installed separation model is tried; `model` names the one used. Without `karaoke_model`, `lead` and `backing` are null.
- `transcribe` takes token times from the recognizer if it has reliable ones (FireRed), otherwise from an installed alignment model, otherwise it estimates them with confidence at most 0.2. Install an alignment model together with a recognizer.
- `align` asks every installed alignment model for the language (three at most) and returns the median per token; `models` in the result names them. With only two, close answers are averaged and otherwise the primary one is kept. `second_opinions: false` uses one model. `second_opinions` in `models.json` lists what to install for it.
- `align` for two singers: lines with `voice` (any name; none means everybody) also get one path per singer over the same audio, and over `voices: {name: stem}` if given. A single path cannot be in two lines at once. Each line keeps the result that fits it best.
- `split_voices {input, out_dir, model?}` → `{files: {male, female} | null, shares, model}`: a stem for the man and one for the woman, for duets only. `expected: true` (a person says that it is a duet) asks for less proof. Twelve excerpts of 8 s decide first (2–4 s on a GPU), so that other songs do not wait for the rest; see `is_duet` in `tasks/voices.py`. It cannot tell two singers of the same sex apart; `tasks/duet.py` separates those with another optional model, but does not know who is who.
- A line for `align` may bring `kana`: hiragana per token, or null, where its reading is not the usual one.
- `score_readings {input, lang: "ja", lines: [{tokens: [{start_ms, end_ms, kana}]}], choices: [{line, tokens: [a, b], readings}]}` → `{models: [{model, exact, scores, fit}]}` tells which reading of a word is sung. Every aligner that writes sounds (MMS-FA, wav2vec2-ja) scores each reading together with three tokens on both sides, in nats and corrected for length (`LENGTH`); `fit` is the distance per symbol from the best it could have written. What the aligners heard is kept for the last few recordings (`KEEP_BYTES`), so this takes under a second after `align`.
- `align` uses line times (`start_ms`, `end_ms`) as hints, not as facts: words are looked for near them, but if the audio fits clearly better elsewhere they are ignored. Good and missing hints therefore often give identical results; they matter when the model alone gets lost.
- `detect_language`: tier max uses FireRedLID (3.55 GB), the other tiers Qwen3-ASR. The server chooses the model itself: FireRedLID if it is installed, or in tier max if Cantonese is chosen together with other languages; otherwise Qwen3-ASR if the chosen languages need it. Qwen3-ASR takes Cantonese for Mandarin and is otherwise as good (BENCHMARK.md). Its own language label is wrong for Japanese and Korean singing, so the worker goes by the script it writes. If the user or the lyrics already give the language, skip the call.
- `melody` runs GAME on the GPU through ONNX Runtime and moves it to the CPU if memory runs out, unless `device` is `cuda`. GAME's sampling is random, so a few short notes differ between runs.
- `melody` checks GAME's notes against the pitch curve. Where the autocorrelation of the audio confirms the curve and the curve holds another pitch for 80 ms, the note is split, corrected or its border moved (`refine`). Slides and ornaments leave a note as it is. A note whose pitch the curve does not support gets confidence 0.25; below 0.3 means unsure.
- `melody` takes `mix` (full song, for beats), `beat_model` and `note_model`; `none` switches beats off, or derives notes from the pitch curve. It also returns `downbeats_ms`.
- Event `waiting_for_gpu` with `needed_mb` and `free_mb` while `wait_vram_s` runs.
- Progress counts of `ensure_models` are in MB. While a model loads, the last progress is repeated every 10 s.
- Error codes: `invalid_input`, `not_found`, `unsupported_format`, `model_missing`, `model_failed`, `gpu_out_of_memory`, `disk_full`, `offline`, `cancelled`, `internal`.

A cancelled task that cannot stop within 0.8 s is reported as cancelled and its result is dropped; the next task starts when it has really stopped.

## Macs with Apple silicon

`auto` uses the GPU through PyTorch's MPS backend (macOS 14 or later). None of this has run on a real Mac yet.

- The first use compares a few operations with the CPU (`mps_counts_right`). Some GPUs return wrong numbers without an error, such as those of virtual Macs. The worker then stays on the CPU.
- `on_device` in `runtime.py` runs every step. After an error, too little memory, NaN or infinity, or a result that is obviously empty, the same step runs once more on the CPU, with a line in the log. A model that failed only on the GPU stays on the CPU until the process ends. Wrong numbers that look plausible are not noticed.
- Memory: at most two thirds of the RAM, never the last 5 GB, and never more than Metal recommends. A model that needs more goes to the CPU. Nothing waits for free memory, because it is that of the whole computer.
- Precision: separation, alignment, pitch and beats in full precision, without autocast. Qwen, Cohere and FireRed in bfloat16, Whisper in float16. Nothing uses float64 on the GPU.
- GAME and HT-Demucs run with ONNX Runtime and stay on the CPU, as does voice detection.

## Models

`models.json` is the manifest shared with the server; its `about` field explains the format. Change `scripts/make_manifest.py` and run it, not the JSON. Measured choices are in [BENCHMARK.md](BENCHMARK.md).

Licenses that matter: BS-RoFormer Leap states no license, the anvuew karaoke weights are GPL-3.0, MMS-FA is CC-BY-NC-4.0, the duet model (`separation.voices`) is CC-BY-NC-SA-4.0, the one for two similar voices (`separation.duet`) states no license. They are downloaded by the user and only loaded as data. `defaults.commercial` lists replacements; there is none for lead/backing, which can be switched off (`models.split_backing`), and none for duets, which stay as they are without it. `align` uses every installed aligner, so MMS-FA must not be installed for commercial use. Notices for the code in `nets/` are in [NOTICE.md](NOTICE.md).

## Code

`server.py` protocol, `runtime.py` device and memory, `tasks/` one file per method, `ctc.py` forced alignment, `text.py` romanisation, `vad.py` phrases, `nets/` network definitions (MIT and Apache-2.0 origins in each header).

## Tests

```
uv run pytest                                     # no models needed, about 25 s
KARA_TEST_DEVICE=cpu uv run pytest -m real        # with installed models
KARA_REQUIRE_MPS=1 uv run pytest tests/test_mps.py -v -rA   # on a Mac: small random networks, GPU against CPU
uv run python bench/chain.py song.flac out --lang ja --start 30 --length 60
```

Audio used for measurements is listed in [tests/ASSETS.md](tests/ASSETS.md); none is stored here.

## Known limits

- One sung language per alignment call; other scripts inside a line are handled, other languages in the same script are read as the main one.
- FireRedASR2 writes simplified Chinese.
- Choirs and recordings from before about 1950 are recognized poorly. Check the confidence before showing such lyrics.
- Token ends follow loudness, not pitch, so a note held into a long reverb tail ends late.
