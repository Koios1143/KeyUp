<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/logo-light.svg">
    <img src="docs/assets/logo-dark.svg" width="440" alt="KeyUp">
  </picture>
</p>

<h1 align="center">KeyUp Karaoke</h1>

<p align="center"><b>Self-hosted karaoke for any song you can find. Paste a link or drop in a file, and it removes the vocals, finds and checks the lyrics, times every word, writes the pitch guide and scores you as you sing.</b></p>

<p align="center">
  <img src="https://img.shields.io/badge/Core-Rust-CE422B.svg?style=flat-square&logo=rust&logoColor=white" alt="Rust">
  <img src="https://img.shields.io/badge/Web-Svelte_5-FF3E00.svg?style=flat-square&logo=svelte&logoColor=white" alt="Svelte 5">
  <img src="https://img.shields.io/badge/Desktop-Tauri_2-24C8DB.svg?style=flat-square&logo=tauri&logoColor=white" alt="Tauri 2">
  <img src="https://img.shields.io/badge/GPU_worker-Python-3776AB.svg?style=flat-square&logo=python&logoColor=white" alt="Python">
  <img src="https://img.shields.io/badge/License-MIT_or_Apache--2.0-555555.svg?style=flat-square" alt="License">
</p>

<p align="center">
  <a href="README.zh-TW.md">繁體中文</a> · <a href="#install">Install</a> · <a href="#what-it-does">What it does</a> · <a href="#how-a-song-is-made">How a song is made</a> · <a href="#models-and-licences">Models and licences</a>
</p>

<p align="center">
  <img src="docs/assets/songs.webp" width="100%" alt="KeyUp song select: the chosen song fills the screen, with a slanted list of songs, difficulty and best scores on the right.">
</p>

> [!WARNING]
> **Early stage.** KeyUp has only been sung with on one Windows PC and one Arch Linux laptop. Settings and the song format can still change without notice. See [Status](#status) for what has not been tested.

## Install

Download the file for your system from [Releases](https://github.com/owenliu0924/KeyUp/releases/latest). Of these, only the Windows files have been tried on a real computer.

| File | How to use it |
| --- | --- |
| `karaoke-<version>-windows-x64-setup.exe` | Installs for the current user. No administrator rights needed |
| `karaoke-<version>-windows-x64-portable.zip` | Unzip the whole folder and run `karaoke.exe`. Everything stays in `data` beside it |
| `karaoke-<version>-macos-arm64.dmg` | macOS 12 or later on Apple silicon. Untested |
| `karaoke-<version>-linux-x64.deb`, `.AppImage` | Ubuntu 22.04 or later, and other distributions. Untested |
| [`packaging/arch`](docs/INSTALL.md#macos-and-linux-desktop-apps) | Arch Linux: build and install with `makepkg -si` |
| `karaoke-server-<version>-…` | Server only, opened from a browser |

The first start asks how you will use it, creates the owner account, and lists every download with its size before fetching anything. The builds are not code-signed, so Windows SmartScreen shows a warning.

KeyUp checks for a new version once a day and tells you when there is one. It downloads and installs it only after you choose to update. The portable copy and the `.deb` package show the notice too, but you replace them yourself.

| | Minimum | Recommended |
| --- | --- | --- |
| System | Windows 10 21H2, macOS 12, Ubuntu 22.04 | Windows 11 |
| Memory | 8 GB | 16 GB |
| GPU | None, but importing is slow | NVIDIA, 8 GB or more |
| Disk | 30 GB | 60 GB or more, SSD |

The step-by-step guide, with macOS, Linux, Docker and NAS, is in [docs/INSTALL.md](docs/INSTALL.md).

## What it does

<p align="center">
  <img src="docs/assets/showcase.webp" width="100%" alt="KeyUp on the stage, in song select and on a phone. The stage shows large lyrics with furigana and romaji below a pitch guide, over the song's video.">
</p>

| Area | What it does |
| --- | --- |
| Import | YouTube, Bilibili and local files, one by one or as a playlist. The song page also searches YouTube and Bilibili, so you can request a song you do not have yet: it takes its place in the queue at once, and later songs go first if it is not ready in time |
| Lyrics | Looks lyrics up online, checks them against what is actually sung, and transcribes the song when nothing matches. Wrong lyrics can be swapped from the queue or the stage. Furigana, romaji, pinyin, jyutping and Tâi-lô. Japanese readings are chosen by listening to the singer |
| Stage | Background video, word-by-word lyrics, a live pitch guide, and PERFECT / GREAT / GOOD / MISS for each line |
| Scoring | Pitch, stability, expression, rhythm, long notes and technique, with a reason for every line. Three difficulty levels |
| Relay | Two to eight people take turns in one song, by line, by section, at random or as you decide. Everybody is scored on their own lines, and there is a team score |
| Duets | With an optional model, a man and a woman each get their own lyrics timing and pitch guide, and you choose whose original voice to hear. Alone, you are scored only on the line you sing |
| Recording and video | Choose for each song whether to record it, and anybody can opt out. Listen to the voices together or separately, and export a landscape or portrait MP4 with lyrics, singer cards and an optional pitch line. Made in the browser, nothing is uploaded |
| Sound | Key and speed changes, guide vocals, microphone effects, echo cancelling and howling suppression |
| Phones | Scan a QR code to queue songs, control the stage, send animated reactions or use the phone as a microphone. No app, no account needed |
| Rooms | One host with a TV, singing alone, or online rooms where friends elsewhere sing the same song and compare scores |
| Several computers | One machine can sing, another store the library, and others with a GPU make new songs, up to eight at the same time |
| Editor | Correct lyrics, timing and notes by hand. Export and import songs as `.kara` |

Songs can be in Mandarin, Cantonese, Taiwanese Hokkien, Japanese, Korean or English. Automatic transcription of Taiwanese is weaker. The interface comes in Traditional Chinese, Simplified Chinese, English and Japanese.

Everything stays on your computer. It goes online only to search for songs and lyrics to download songs, tools and models, and to ask GitHub once a day whether there is a new version, which you can turn off. There is no telemetry.

## How a song is made

```
link or file ─→ separate vocals ─→ split lead and backing ─→ find lyrics ─→ check against the vocals
                                                                                    │
      sing ←── pitch guide, sections, difficulty ←── time every word ←── keep, fix or transcribe
```

A song can be sung as soon as the vocals are separated; timing and the pitch guide are added when they are ready. **Simple mode**, a setting of the host, skips the models entirely: just music, video and lyrics, with no scoring.

Four presets set the models: **Fast**, **Balanced** and **Best** for an NVIDIA GPU, and lighter ones for the processor alone. Every preset separates lead from backing vocals, so the pitch guide follows the lead.

| Preset | Models (Mandarin, Japanese, Korean, English) | Needs |
| --- | --- | --- |
| Processor only | 1.4 to 2.2 GB | No GPU. Separation takes about three times the length of the song on eight cores |
| Fast | 8.2 GB | About 4 GB of video memory |
| Balanced | 9.0 GB | About 4 GB of video memory |
| Best | 16.9 GB | 10 GB of video memory (8 GB works while nothing else needs it), 16 GB of memory |

The GPU presets also download a Python environment of about 2.3 GB.

## Repository

```
crates/kara-core       Shared types and settings; generates the TypeScript types
crates/kara-server     HTTP and WebSocket API, rooms, accounts; serves the web app
crates/kara-pipeline   Importing: the steps that turn a file into a song
crates/kara-media      YouTube, Bilibili, FFmpeg, decoding
crates/kara-lyrics     Lyrics sources, formats, checking and readings
crates/kara-ml         Model store, GPU queue, native ONNX inference
crates/kara-dsp        Pitch detection, scoring, microphone effects, echo cancelling
crates/kara-audio      Real-time audio on the host
crates/kara-wasm       kara-dsp for the browser
workers/ml             Python worker for the GPU models
web                    Web app (Svelte 5, TypeScript, Vite)
apps/desktop           Desktop app (Tauri 2)
```

## Building from source

You need Rust 1.92, Node.js 22.12 and pnpm 11 or newer, plus Visual Studio Build Tools on Windows. The other systems' packages are listed in [docs/INSTALL.md](docs/INSTALL.md#building-from-source).

```powershell
./scripts/dev.ps1 -Demo     # server and web app with synthetic demo songs
./scripts/build.ps1         # everything; the results are in dist/
```

On macOS and Linux, use `scripts/build.sh`.

## Guides

- [Install and deploy](docs/INSTALL.md): desktop, server, Docker, HTTPS for phone microphones, several computers, amplifiers and kiosks.
- [Making a skin](docs/SKINS.md): file format, names for CSS, limits.
- [Contracts](docs/CONTRACTS.md): files, REST and WebSocket API, the audio engine.
- [Design](DESIGN.md): the rules the interface follows.

## Status

Pitch detection, scoring, echo cancelling and howling suppression were measured with recordings and simulated rooms. Not tested yet:

- Amplifiers, mixers and speakers in a real room
- Phones as microphones, and iPhones in general
- The macOS desktop app, Linux distributions other than Arch, and the Docker image
- A complete install on a clean computer

## Models and licences

KeyUp's own code is available under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your choice.

**The models are not included, and the default presets are for personal use.** They are downloaded from their authors when you choose them, each under its own licence. One does not allow commercial use (MMS forced aligner, CC-BY-NC-4.0), and one states no licence, so ask its author first (BS-RoFormer Leap Xe, in Best). The optional model for duets does not allow commercial use either (CC BY-NC-SA 4.0), and the one for two similar voices states no licence (MelBand RoFormer Duet). The lead and backing split is GPL-3.0: commercial use is allowed, but passing the model on to others comes with the GPL's conditions. The app shows every licence before downloading. The [full table](README.zh-TW.md#模型與授權) lists them, with what to change for a venue or public service.

FFmpeg, yt-dlp, Deno and uv are separate programs, also downloaded when needed. Third-party packages and their licences are in [`web/public/licenses.txt`](web/public/licenses.txt). The animated emoji are Google's [Animated Noto Emoji](https://googlefonts.github.io/noto-emoji-animation/), CC BY 4.0.

You need the rights to the songs and lyrics you use, and to any public performance. YouTube's terms of service do not allow downloading videos, and some lyrics sources have no official public API; whether to use them is your decision. KeyUp is not affiliated with any of the services, artists or karaoke companies it mentions.

Song titles, lyrics, covers and video frames in the screenshots belong to their owners and only show what the program looks like.
