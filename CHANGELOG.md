# Changelog

Every notable change to KeyUp. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). While the version starts with 0, a new minor version can change settings and the song format.

## [Unreleased]

## [0.3.5] - 2026-12-31

### Changed
- Result page: select a line to play the recording from there on; play and pause stay at the bottom of the page ([#23], [@Koios1143]).

### Fixed
- The pitch map on the result page stays where you moved it while a recording plays; "Back to playback" follows the recording again ([#19], [@Koios1143]).
- iPhones: "Listen to recording" starts with one press, and recordings are heard with the ring switch on silent ([#21], [@Koios1143]).
- The button that stops a recording says "Pause playback" ([#20], [@Koios1143]).
- iPhones: no more black blocks behind the judgements on the stage ([#26], [@Koios1143]).
- Reprocess, and turning a Simple song into a Full one, use the computer that processes songs, and wait for it while it is off. On a computer without models they ended at once and changed nothing ([#24]).
- The suggested key takes into account that a song can be sung an octave lower or higher, so it is no longer -6 for most songs of a higher voice ([#25]).

## [0.3.4] - 2026-12-30

### Added
- Choose where the models are kept, for example on another drive: during the first setup, or later in Settings → Models. Models that are already downloaded and the Python environment move along.
- Search the lyrics of a song in the library again: Reprocess on the page of the song.

### Fixed
- Lyrics no longer run ahead after a pause in the middle of a line when the lyrics source left that pause out.
- Japanese readings: a kanji that stands alone is read as a word of its own (水 as mizu, not sui), numbers are read together with what they count (三本 sanbon, 三日 mikka), and 々 repeats the sound before it.
- Japanese readings: romaji that a lyrics site made by machine are only used if the recording agrees, readings written over the words count from every source, and a word is read the same way all through the song.
- A long note at the end of a line keeps its color until the singer stops.
- The line with the title and artist above the lyrics is no longer shown as something to sing.
- Lyrics sources that refused to answer are asked again when none of the lyrics that were found fit the recording.

For songs that are already in the library, open the song, choose Reprocess and then "Search lyrics again and time them".

## [0.3.3] - 2026-12-29

### Fixed
- Online rooms: a singer who leaves the stage and opens it again is heard by the others ([#17], [@love306]).
- Online rooms: the backing track no longer jumps every moment on devices whose sound comes out late ([#18], [@love306]).
- Online rooms: the room shows the microphone as off after the singer has left the stage.

## [0.3.2] - 2026-12-28

### Added
- Jellyfin, Navidrome (and other servers with the Subsonic API) and Plex: connect your own music server, search it and import songs, albums and playlists. Plex has not been tried with a real server yet.
- A Docker image, `ghcr.io/owenliu0924/keyup`, for x86-64 and ARM64. NVIDIA graphics cards work with the same image.
- Macs with Apple silicon, macOS 14 and at least 16 GB of memory prepare songs on their GPU, and fall back to the processor when that fails. Tested on a virtual Mac, not yet on a real one.

### Changed
- On those Macs, the recommended preset now means a preset for the GPU, so KeyUp asks to download other models. Choose Fast to stay on the processor.
- The Compose files use the published image. `packaging/docker/Dockerfile.cuda` is gone; add `--gpus all` or `docker-compose.cuda.yml` instead.

### Fixed
- In practice mode, the switch and its label no longer cover the line number and the stop button.
- On the Rooms page, the note about sound no longer touches the heading below it.

## [0.3.1] - 2026-12-28

### Added
- Guides for contributors and maintainers, a security policy, this changelog and a [list of all models](docs/MODELS.md).

### Changed
- Logs, error details, the command line help and the API documentation are in English, and so are all code comments and developer documents.
- The installer is in English when Windows uses a language that KeyUp does not have.
- The code is formatted with rustfmt, Prettier and Ruff. `git config blame.ignoreRevsFile .git-blame-ignore-revs` hides that commit in `git blame`.

## [0.3.0] - 2026-12-28

### Added
- Online rooms where everyone sings the same song at the same time on their own device, with a waiting room, a live ranking, watchers and shared results.
- Invite links that friends open in a browser, a connection check and a hosting guide with pictures.
- Five scenarios (on your own, living room, party, friends far away, server) that remember their settings.
- Skins: rank and judgement pictures, backgrounds, fonts, sounds, colors and CSS, with an editor. See [docs/SKINS.md](docs/SKINS.md).
- Four styles for the song list, and the difficulty number on phones.
- Skip the intro, breaks and outro ([#14], [@Koios1143]).
- Symbols and an optional count for singing techniques ([#16], [@Koios1143]).
- The key you used last time, one tap away ([#15], [@Koios1143]).
- A mark that shows who is being recorded ([#13], [@Koios1143]).

### Changed
- A song that is cut short keeps its score and recordings ([#12], [@Koios1143]).

### Fixed
- In online rooms, only the person who opened the room heard the music.
- Microphones stayed silent after a pause ([#9], [@Koios1143]).
- Some kanji had readings that did not fit the word ([#10], [@Koios1143]).
- The lines of the pitch grid were not evenly spaced ([#11], [@Koios1143]).
- KeyUp could become unreachable after a change of the network settings.

## [0.2.7] - 2026-12-27

### Added
- Lyrics next to the preview, with a play button and a seek bar.
- Previews on phones while somebody else sings.
- Four seconds to get ready when a song starts with its first line.
- An optional start line in the pitch guide.
- A package for Arch Linux, built from source.

### Changed
- Sorting the song list is now a button.

### Fixed
- The lyrics on the remote disappeared for a moment after every action.
- Panels on iPhones only dimmed the page, and messages had no text.
- The page behind an open panel scrolled on phones, and quick taps zoomed the page.
- Backing vocals disappeared from the stage too early.
- The song list lost its position.
- Linux: the video flashed black, and the stage ignored the chosen display.

Most of 0.2.7 was made by [@Koios1143].

## [0.2.6] - 2026-12-27

### Added
- One button to request a song, from the library, YouTube, Bilibili or a link.
- "Keep in library after singing".
- "Choose lyrics" in the queue and on the stage.
- Limits for the length of the queue and for adding playlists.

### Changed
- The queue has its own tab on phones and shows the state and length of every song.
- Simple mode is a setting of the host.
- Only people who may add songs see the import page.

### Fixed
- The remote on phones jumped while the lyrics changed.
- The romaji of Japanese songs follows the romaji that comes with the lyrics.
- The language of a song is checked against what is sung.
- Simple mode could use the lyrics of a different song.
- Bilibili links with a language in the address could not be opened.

## [0.2.5] - 2026-12-26

### Added
- Play only the notes in the song editor (`P`).
- "Listen" on the result screen, and a mark on songs that have a recording.

### Fixed
- KeyUp explains why the music of a recording cannot be loaded, and lets you try again.
- A long note in the song editor kept sounding after a pause.

## [0.2.4] - 2026-12-26

### Changed
- "Check" in the song editor now says "Timing unsure" and can be confirmed.

### Fixed
- Songs from Bilibili failed with an older yt-dlp. KeyUp now updates its own copy when a site refuses a download.

## [0.2.3] - 2026-12-26

### Added
- Single room: everyone uses the room of the host.
- A spinner while KeyUp searches YouTube and Bilibili.

### Fixed
- Previews from another room still played on the host.
- Previews on a phone stop while its microphone is on.

## [0.2.2] - 2026-12-26

### Added
- Better video export: clips, fades, square format, own background and cover image, in the background.
- Automatic alignment of recordings.
- Sing on your own device when you open somebody else's KeyUp from outside.
- KeyUp asks about updates when it starts.
- A guide vocal level per person or for the whole stage.
- The owner can set a PIN for a member who forgot it.

### Fixed
- A song that was started before it was ready stayed at 0 points.
- Previews played on top of each other and on top of the song.
- There was no pause button in another room.
- Parts of the melody without lyrics were scored.
- Exported videos had slightly wrong colors in some players.

## [0.2.1] - 2026-12-25

### Fixed
- Accounts can be created from outside the network, with the room code and a PIN.
- KeyUp hears the language of a song again when Qwen3-ASR is the only speech model.

## [0.2.0] - 2026-12-25

### Added
- Relay: two to eight people take turns in one song.
- Animated reactions from phones.
- Recording for each song, listening on the result page, and video export.
- Lyrics timing and a pitch guide for each singer of a duet, with an optional model.
- Search on YouTube and Bilibili from the song page.
- A maximum song length.
- Up to eight computers can process new songs at the same time.
- Return to the stage automatically.

### Changed
- KeyUp listens to the singer to choose between Japanese readings.

### Fixed
- Deleting your recording deleted those of the people you sang with.
- Recordings drifted after a part was skipped or repeated.
- The pinyin of 重 in words such as 重來, and Japanese words in old spelling.

## [0.1.4] - 2026-12-25

### Fixed
- Singing in an online room from outside was not scored.
- External links in the Windows app open with a normal click.
- PINs have at least 6 digits everywhere.
- Failed latency calibration explains what to do.

## [0.1.3] - 2026-12-25

The first public release.

[Unreleased]: https://github.com/owenliu0924/KeyUp/compare/v0.3.2...HEAD
[0.3.2]: https://github.com/owenliu0924/KeyUp/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/owenliu0924/KeyUp/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/owenliu0924/KeyUp/compare/v0.2.7...v0.3.0
[0.2.7]: https://github.com/owenliu0924/KeyUp/compare/v0.2.6...v0.2.7
[0.2.6]: https://github.com/owenliu0924/KeyUp/compare/v0.2.5...v0.2.6
[0.2.5]: https://github.com/owenliu0924/KeyUp/compare/v0.2.4...v0.2.5
[0.2.4]: https://github.com/owenliu0924/KeyUp/compare/v0.2.3...v0.2.4
[0.2.3]: https://github.com/owenliu0924/KeyUp/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/owenliu0924/KeyUp/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/owenliu0924/KeyUp/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/owenliu0924/KeyUp/compare/v0.1.4...v0.2.0
[0.1.4]: https://github.com/owenliu0924/KeyUp/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/owenliu0924/KeyUp/releases/tag/v0.1.3
[#9]: https://github.com/owenliu0924/KeyUp/pull/9
[#10]: https://github.com/owenliu0924/KeyUp/pull/10
[#11]: https://github.com/owenliu0924/KeyUp/pull/11
[#12]: https://github.com/owenliu0924/KeyUp/pull/12
[#13]: https://github.com/owenliu0924/KeyUp/pull/13
[#14]: https://github.com/owenliu0924/KeyUp/pull/14
[#15]: https://github.com/owenliu0924/KeyUp/pull/15
[#16]: https://github.com/owenliu0924/KeyUp/pull/16
[#17]: https://github.com/owenliu0924/KeyUp/issues/17
[#18]: https://github.com/owenliu0924/KeyUp/issues/18
[#19]: https://github.com/owenliu0924/KeyUp/pull/19
[#20]: https://github.com/owenliu0924/KeyUp/pull/20
[#21]: https://github.com/owenliu0924/KeyUp/pull/21
[#23]: https://github.com/owenliu0924/KeyUp/pull/23
[#24]: https://github.com/owenliu0924/KeyUp/issues/24
[#25]: https://github.com/owenliu0924/KeyUp/issues/25
[#26]: https://github.com/owenliu0924/KeyUp/pull/26
[@Koios1143]: https://github.com/Koios1143
[@love306]: https://github.com/love306
