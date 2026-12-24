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
| `CUDA_VISIBLE_DEVICES=-1` | CPU only |

## Methods

`probe`, `ensure_models`, `separate`, `transcribe`, `align`, `melody`, `detect_language`, `unload`, `cancel` as in the contract. Additions:

- Every task also takes `device` (`auto`, `cuda`, `cpu`), `wait_vram_s` and `tier` (`max`, `standard`, `light`, `commercial`; used when no model id is given).
- `separate` returns `no_lead: true` when the lead/backing model puts most of the voice into backing. `lead` is then the whole vocal track and `backing` is silent. This happens with choirs, but also with some solo singers, so it does not mean that there is nobody to score. If a model finds no vocals although a voice is audible, another installed separation model is tried; `model` names the one used. Without `karaoke_model`, `lead` and `backing` are null.
- `transcribe` takes token times from the recogniser if it has reliable ones (FireRed), otherwise from an installed alignment model, otherwise it estimates them with confidence at most 0.2. Install an alignment model together with a recogniser.
- `align` asks every installed alignment model for the language (three at most) and returns the median per token; `models` in the result names them. With only two, close answers are averaged and otherwise the primary one is kept. `second_opinions: false` uses one model. `second_opinions` in `models.json` lists what to install for it.
- `align` uses line times (`start_ms`, `end_ms`) as hints, not as facts: words are looked for near them, but if the audio fits clearly better elsewhere they are ignored. Good and missing hints therefore often give identical results; they matter when the model alone gets lost.
- `detect_language`: tier max uses FireRedLID (3.55 GB), the other tiers Qwen3-ASR. The server chooses the model itself: FireRedLID if it is installed, or in tier max if Cantonese is chosen together with other languages; otherwise Qwen3-ASR if the chosen languages need it. Qwen3-ASR takes Cantonese for Mandarin and is otherwise as good (BENCHMARK.md). Its own language label is wrong for Japanese and Korean singing, so the worker goes by the script it writes. If the user or the lyrics already give the language, skip the call.
- `melody` runs GAME on the GPU through ONNX Runtime and moves it to the CPU if memory runs out, unless `device` is `cuda`. GAME's sampling is random, so a few short notes differ between runs.
- `melody` checks GAME's notes against the pitch curve. Where the autocorrelation of the audio confirms the curve and the curve holds another pitch for 80 ms, the note is split, corrected or its border moved (`refine`). Slides and ornaments leave a note as it is. A note whose pitch the curve does not support gets confidence 0.25; below 0.3 means unsure.
- `melody` takes `mix` (full song, for beats), `beat_model` and `note_model`; `none` switches beats off, or derives notes from the pitch curve. It also returns `downbeats_ms`.
- Event `waiting_for_gpu` with `needed_mb` and `free_mb` while `wait_vram_s` runs.
- Progress counts of `ensure_models` are in MB. While a model loads, the last progress is repeated every 10 s.
- Error codes: `invalid_input`, `not_found`, `unsupported_format`, `model_missing`, `model_failed`, `gpu_out_of_memory`, `disk_full`, `offline`, `cancelled`, `internal`.

A cancelled task that cannot stop within 0.8 s is reported as cancelled and its result is dropped; the next task starts when it has really stopped.

## Models

`models.json` is the manifest shared with the server; its `about` field explains the format. Change `scripts/make_manifest.py` and run it, not the JSON. Measured choices are in [BENCHMARK.md](BENCHMARK.md).

Licences that matter: BS-RoFormer Leap states no licence, the anvuew karaoke weights are GPL-3.0, MMS-FA is CC-BY-NC-4.0. They are downloaded by the user and only loaded as data. `defaults.commercial` lists replacements; there is none for lead/backing, which can be switched off (`models.split_backing`). `align` uses every installed aligner, so MMS-FA must not be installed for commercial use. Notices for the code in `nets/` are in [NOTICE.md](NOTICE.md).

## Code

`server.py` protocol, `runtime.py` device and memory, `tasks/` one file per method, `ctc.py` forced alignment, `text.py` romanisation, `vad.py` phrases, `nets/` network definitions (MIT and Apache-2.0 origins in each header).

## Tests

```
uv run pytest                                     # no models needed, about 25 s
KARA_TEST_DEVICE=cpu uv run pytest -m real        # with installed models
uv run python bench/chain.py song.flac out --lang ja --start 30 --length 60
```

Audio used for measurements is listed in [tests/ASSETS.md](tests/ASSETS.md); none is stored here.

## Known limits

- One sung language per alignment call; other scripts inside a line are handled, other languages in the same script are read as the main one.
- FireRedASR2 writes simplified Chinese.
- Choirs and recordings from before about 1950 are recognised poorly. Check the confidence before showing such lyrics.
- Token ends follow loudness, not pitch, so a note held into a long reverb tail ends late.
