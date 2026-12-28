# kara-ml

Downloads, selects and runs models. Layers above see only `MlEngine`.

## Interface

- `detect_hardware(dir)`, `recommend_tier`: CPU, RAM, GPU, disk space and the recommended tier. NVIDIA cards are read with nvidia-smi.
  A Mac with Apple silicon and macOS 14 or later counts as a GPU (`GpuInfo.mps`) whose memory is a share of the RAM: two thirds, but never the last 5 GB.
  8 GB of RAM (3 GB for models) is treated like a computer without a GPU, 16 GB recommends `Standard`, 22 GB and more `Max`. `KARAOKE_MPS=0` turns this off.
- `ModelStore`: reads `workers/ml/models.json` (embedded at build time; `<models>/models.json` can override it) and `assets/native_models.json`.
  Downloads resume, are verified with SHA-256, support a Hugging Face mirror, and can be canceled and deleted.
- `Router`: picks an engine for each task by `ModelTier` and falls back to the next one on failure. Must be created inside a Tokio runtime.
  - `WorkerEngine`: installs a Python environment with uv into `<data>/worker-env` (CPU PyTorch is hash-checked against `workers/ml/torch-cpu.txt`) and talks to the worker over JSON lines;
    it restarts after a crash (with increasing intervals) and exits when idle to free video memory.
    On a Mac (`Accelerator::Mps`) it uses the same environment as on the CPU, so nothing is downloaded again. The worker repeats on the CPU what fails on the GPU;
    if the process dies or hangs instead, `WorkerEngine::on_mac` asks again with `device: cpu` and keeps that method off the GPU until the engine is created anew.
  - `NativeEngine` (feature `native`): needs no Python. Separation, pitch, notes and alignment; transcription quality is marked `Basic`, and it does not split backing vocals.
    A four-minute song uses at most about 2.4 GB of memory, and models are released after one idle minute. `native/graph.rs` splits the separation model's attention into ten parts at load time and computes them in turn,
    with identical results; `load` in `native/models.rs` explains why the other settings cannot use the ONNX Runtime defaults (which would use 17 GB).
- Running a task downloads nothing. `needs(work)` returns the missing required items, the items that would only improve the result, and whether installed models can stand in;
  a task with a required item missing returns `ModelMissing`. `permit(ids)` records the items the user agreed to (`<models>/permitted.json`), and `install(ids)` downloads them.
- `TaskCtx::installed_only`: when the usual model is missing, use any installed model that can do the job.
- Downloading a transcription model also downloads the alignment models; the `Max` tier adds `second_opinions`, and alignment takes the median of several models.
- `ModelSettings.split_backing = false`: the lead/backing vocals model is neither downloaded nor used, and `lead` equals the full vocals.
- When the data folder is on a FAT or exFAT disk, uv's Python is installed in the user's folder instead, because those formats do not support links.
- `TitleReader` (`MlEngine::read_title`): uses Qwen3.5-2B to read the song title, artist and search terms from the video title, uploader, file name, tags and description.
  - Run by llama.cpp's `llama-server`, which listens only on a random port on `127.0.0.1`, with a new key on every start. It is shut down after 90 idle seconds or when the program exits.
  - Uses the GPU when it is free and releases it right away when no song is waiting; when the GPU is busy it uses the CPU instead of queuing.
  - `expect()` loads the model ahead of time and sends a fixed prompt once. When another task wants the GPU (`GpuGate::wanted`) it yields immediately and stands by on the CPU for up to 10 minutes.
  - Loading and preparation get at most 90 seconds, then each question at most 15 seconds; on timeout the connection is cut and the server stops that question.
  - On the CPU it uses at most half of the physical cores and, on Windows, runs below normal priority, leaving the computing power for playback.
  - All inputs have length limits. Names that cannot be found in the input text are always discarded; the output is only used to search and suggest names.
  - When it is not installed (1.3 GB), fails or is turned off (`ModelSettings.read_titles`), the caller uses rules instead.
- Language detection (`Manifest::lid_model`): FireRedLID (`High`) is needed when Cantonese and other languages are selected, or when several languages are selected and none of their transcription models can tell the language;
  otherwise Qwen3-ASR (`Basic`) is used. It is not needed when only one language is selected. An installed FireRedLID always takes priority.
- `if_installed` (models.json), applied at the `Max` tier: Cantonese uses FireRedASR2 when it is installed and Qwen3-ASR otherwise; it is not downloaded just for Cantonese.
- When lead and backing vocals cannot be told apart (`no_lead`, also common for solo singing), `lead` equals the full vocals; it does not mean a choir.
- ffmpeg and the worker's decoder open only local files, with the same format and length limits as kara-media.
- `GpuGate`: queues GPU jobs until there is enough video memory; it never closes other programs. On a Mac it only keeps jobs one after another:
  the memory belongs to the whole computer and macOS makes room by itself, so `start_vram_mb` and `wait_for_vram` have no effect.
- `TaskCtx`: progress, waiting for the GPU, preparation steps and cancellation.

Environment variables: `KARAOKE_WORKER_DIR` (use this copy of the worker source), `KARAOKE_WORKER_PYTHON` (use this Python, without installing),
`KARAOKE_ORT_DYLIB` (the ONNX Runtime to load), `KARAOKE_MPS=0` (leave the GPU of a Mac alone), `UV_CACHE_DIR`.

## Tests

    cargo test -p kara-ml
    # Real models, downloaded to KARAOKE_MODELS (about 2 GB)
    cargo test -p kara-ml --test native_models -- --ignored --nocapture

## Known limits

- Only NVIDIA cards and Macs with Apple silicon are used; other GPUs fall back to the CPU.
- The use of the GPU on Macs is tested with fakes only. How much memory the models take there has not been measured: `vram_mb` comes from CUDA, where most of them run in half precision.
- The title model stays on the CPU on Macs, and so do the native engine and the models for ONNX Runtime.
- `llama-server` has only been run on Windows x64; the Linux, macOS and Windows ARM files have only been checked by hash and content list.
- ONNX Runtime can be loaded only once per process, so an update needs a restart.
- Native transcription (Omnilingual CTC 1B v2) often fails to recognize words in old recordings and choirs; words it did not catch get times interpolated from the words around them.
- v1 is not used: on singing it mostly outputs only blanks, and so does the full precision version.
