# Contracts

What all modules agree on. The types in `crates/kara-core/src` are authoritative. The TypeScript version is generated from them into `web/src/lib/api/types/` (`cargo test -p kara-core --features ts`). **Do not edit the generated files by hand.** Before changing kara-core, check what it affects. During development only the lead may change it.

## 1. General rules
- Time is always in milliseconds, in fields ending in `_ms`. Pitch is always MIDI (floating point). Volume is always dB or 0–1.
- Code, comments and logs may be in English or Traditional Chinese. **Interface text is professional and direct**, and comes in Traditional Chinese, Simplified Chinese, English and Japanese. It goes through the i18n dictionaries and is never hard-coded in components.
- Errors use `ApiError { code, message, retryable }`. The interface translates by code and does not show message.
- Rust edition 2024, clean under `cargo clippy`, no `unwrap()` on external input. Libraries use `thiserror`, executables use `anyhow`.
- Licensing: do not bring in GPL/AGPL code or link to GPL/AGPL libraries. GPL tools may only run as separate processes.
- Test material may only be sound we synthesised ourselves, public domain or CC-licensed content. Do not put copyrighted lyrics or audio files in the repo.
- Every external network request uses the User-Agent `karaoke/0.1` and must not carry user data.

## 2. Folders
```
<data>/                     Default %LOCALAPPDATA%/karaoke or ~/.local/share/karaoke, KARAOKE_DATA overrides it
  settings.json             AppSettings
  music-servers.json        Connected music servers and their sign-ins, see "Music servers"
  karaoke.db                SQLite: songs index, profiles, performances, rooms, badges
  tools/                    yt-dlp, ffmpeg, uv, deno (versioned)
  models/                   Model files; KARAOKE_MODELS overrides it, see "Where the models are"
  worker-env/               Python environment created by uv
  models-folder.json        {folder}: another folder for models/, worker-env/ and cache/uv
  tls/  uploads/  avatars/  recordings/  logs/
  library/<song_id>/        Song package; library_path can change the location
    song.json  chart.json  f0.json  conflicts.json  candidates.json
    original.flac  instrumental.flac  lead.flac  backing.flac  vocals.flac
    video.mp4 (H.264/AAC or the original VP9/AV1 file, may have no audio track)  cover.jpg
```
During development, `KARAOKE_DATA` and `KARAOKE_MODELS` can set where data and models are. All audio tracks are 48 kHz stereo, have exactly the same length, and start at second 0 of the video.

## 3. REST `/api/v1`
JSON. Sign in with `Authorization: Bearer <token>` or the cookie `kara_token`. Lists support `?q=&lang=&sort=&limit=&cursor=` and return `{ items, next_cursor, total }`.

| Method and path | Description | Response |
|---|---|---|
| GET /info | No sign-in needed | ServerInfo |
| GET /hardware | Owner | HardwareInfo |
| GET·PATCH /settings | Owner. PATCH is a JSON merge patch | AppSettings |
| POST /setup | `{scenario, owner:{name,pin?}, library_path?, tier, languages?}`, only while setup is not finished | `{token, settings}` |
| GET /songs | `sort=recent|title|artist|played|added|difficulty`; `filter=favorites|review|unsung` | List of Song |
| GET·PATCH·DELETE /songs/{id} | PATCH is limited to metadata such as the title | Song |
| GET·PUT /songs/{id}/chart | PUT is how the editor saves. The `ETag` of GET is the version. If PUT carries `If-Match` and someone else has changed the chart, it returns 409 `conflict` and does not overwrite | Chart |
| GET /songs/{id}/f0 | | F0Track |
| GET /songs/{id}/conflicts · POST …/conflicts/{cid} `{use_heard}` | | LyricConflict[] |
| GET /songs/{id}/lyrics/candidates · POST …/lyrics/apply `{origin, external_id}` or `{text}` | Runs alignment again, returns a job | LyricCandidate[] / ImportJob |
| POST /songs/{id}/reprocess `{stages:[Stage]}` | | ImportJob |
| GET /songs/{id}/files/{name} | Supports Range, ETag and long caching | File |
| GET /songs/{id}/export?format=lrc|elrc|ass|ttml|ultrastar|srt | | File |
| GET /songs/{id}/leaderboard?since= | The best performance of each person; `since` (UnixMs) counts only later ones | Performance[] |
| GET /search?q=&platform=&server= | Online search; `server` searches one connected music server | SearchHit[] |
| /import/servers, /import/plex | See "Music servers" | |
| POST /imports ImportRequest | | ImportJob |
| GET /imports · GET·DELETE /imports/{id} · POST …/{id}/retry | | ImportJob |
| POST /uploads | multipart `file` | `{upload_id, name}` |
| GET /models · POST·DELETE /models/{id}/download · DELETE /models/{id} | DELETE …/download stops the download | ModelInfo[] |
| POST /models/plan · POST /models/install · POST /imports/{id}/models | See "Singing languages and the download list" | DownloadPlan / DownloadPlan / ImportJob |
| /models/tiers, /tools, /storage, /library/rescan, /tokens | See "Maintenance endpoints for the settings page" | |
| GET /audio/devices · POST /audio/calibrate | Native audio | AudioDevice[] / `{round_trip_ms, confidence}` |
| GET /profiles | For the screen where people choose who they are | Profile[] |
| POST /profiles `{name, pin?, avatar?, room?}` | Outside the network (`ServerInfo.outside`) `pin` is required, and so is `room` (the room code) unless a guest or member is signed in. Without the right code: `room_code_required` (403) | `{token, me}` |
| POST /auth/login `{profile_id, pin?}` · GET /auth/guest (the next guest name) · POST /auth/guest `{name?, room?}` · POST /auth/logout | | `{token, me}` |
| GET·PATCH /me | profile, singer, ui, pin, failed_logins_seen | Me |
| PUT /me/avatar · PUT /me/banner | The image itself as the body | Profile |
| PUT·DELETE /me/favorites/{song_id} | | 204 |
| GET /profiles/{id} · …/stats · …/performances · …/badges | | Profile / ProfileStats / Performance[] / Badge[] |
| POST /performances · GET·DELETE /performances/{id} · PUT …/{id}/recording | | Performance |
| GET /rooms/{code} · POST /rooms `{name, mode}` | | Room |
| GET /qr.svg?text= | | SVG |
| GET /openapi.json · GET /docs | | |
| WS /ws | See protocol.rs: send Hello first | |

The server also serves the static files of the frontend (`web/dist`, embedded). Every path outside `/api` returns index.html.

## 4. Rust module interfaces
```rust
// kara-dsp (must not depend on std::thread or files; must compile to wasm)
pub struct PitchDetector; impl { new(sample_rate: f32) ; listening(sample_rate: f32) /* for microphones, adds a small model */ ; push(&mut self, mono: &[f32], out: &mut Vec<RawPitch>) }   // MPM, hop 10 ms
pub struct Scorer; impl { new(chart: &Chart, part: Part, key: i8, difficulty: Difficulty); push(&mut self, f: PitchFrame) -> Option<LiveScore>; seek(&mut self, ms: f64); finish(self) -> ScoreResult }
pub struct BleedCanceller; impl { new(sr, max_delay_ms); process(&mut self, mic: &mut [f32], reference: &[f32]) }
pub fn analyze_range(notes: &[Note]) -> Option<VocalRange>; pub fn estimate_difficulty(...) -> f32; pub fn difficulty_parts(chart: &Chart) -> Option<DifficultyParts>; pub fn suggest_key(song: &VocalRange, singer: &VocalRange) -> i8;

// kara-audio: the native engine, on its own thread, commands arrive through a channel
pub trait StageAudio: Send { load(SongPaths, &Chart), play, pause, seek, set_transport(&Transport), set_mics(&[MicConfig]), position_ms() -> f64, events() -> Receiver<AudioEvent> }  // AudioEvent::{Pitch, Live, Ended, DeviceLost, Position}
pub fn list_devices() -> Vec<AudioDevice>; pub fn calibrate(...) -> Result<Calibration>;

// kara-media
#[async_trait] pub trait MediaSource { platform(), matches(url) -> bool, search(q, limit) -> Vec<SearchHit>, probe(url) -> MediaInfo, fetch(url, opts, progress) -> FetchedMedia }
pub struct Tools; // installs, updates and locates yt-dlp / ffmpeg / deno
pub async fn decode_to_flac(...); pub async fn loudness(...); pub fn dominant_color(...);

// kara-lyrics
#[async_trait] pub trait LyricProvider { origin(), search(&SongQuery) -> Vec<LyricCandidate>, fetch(id) -> RawLyrics }
pub fn verify(raw: &RawLyrics, heard: &[HeardSegment], lang) -> Verification { score, offset, pieces, conflicts, verdict: Accept|Patch|Reject }
pub fn annotate(lines: &mut [Line], lang, heard_kana: Option<..>);  // ruby, roman, splitting into tokens
pub mod formats { lrc, elrc, yrc, qrc, krc, ttml, ass, srt, ultrastar }

// kara-ml
#[async_trait] pub trait MlEngine { separate, transcribe, align, melody, detect_language, unload }  // two implementations: WorkerEngine (Python) and NativeEngine (ort)
pub struct ModelStore; pub fn detect_hardware() -> HardwareInfo; pub struct GpuGate; // queueing for VRAM

// kara-pipeline
pub struct Pipeline { submit(ImportRequest), cancel(id), subscribe() -> broadcast::Receiver<PipelineEvent> }
```
`HeardSegment { start_ms, end_ms, text, tokens: Vec<{text,start_ms,end_ms,confidence}> , lang}` is defined in kara-lyrics and reused by kara-ml.

## 5. Python worker (`workers/ml`)
JSON Lines over stdio, UTF-8, one message per line. stdout may only carry protocol messages; logs go to stderr. After starting, it first sends `{"event":"ready","version":1}`.
```
→ {"id":1,"method":"separate","params":{...}}
← {"id":1,"event":"progress","value":0.42,"done":null,"total":null}
← {"id":1,"result":{...}}   or   {"id":1,"error":{"code":"gpu_out_of_memory","message":"..."}}
→ {"id":2,"method":"cancel","params":{"target":1}}
```
| method | params | result |
|---|---|---|
| probe | | `{torch, cuda, device, vram_total_mb, vram_free_mb}` |
| ensure_models | `{ids, mirror?}` | `{paths}`, reports download progress |
| separate | `{input, out_dir, model, karaoke_model?, stems}` | `{files:{instrumental,vocals,lead,backing}}` 48k FLAC, same length as the input |
| transcribe | `{input(vocals), lang?, model}` | `{lang, segments:[HeardSegment]}` |
| align | `{input(lead vocals; if some lines are uncertain, aligned once more against the full vocals), lang, model, lines:[{id,text,tokens:[..],start_ms?,end_ms?,kana?:[..],voice?}], voices?:{name:stem}, pair?:[voice 1, voice 2]}` | `{lines:[{id,tokens:[{start_ms,end_ms,confidence}],fits?:[0-1,0-1]}]}` (`fits`: how well a line with a `voice` is found in each of `pair`) |
| score_readings | `{input, lang:"ja", model, lines:[{tokens:[{start_ms,end_ms,kana}]}], choices:[{line,tokens:[a,b],readings:[..]}]}` | `{models:[{model,exact,scores:[[..]],fit:[[..]]}]}` which reading of a word is sung, right after `align` with the same recording |
| melody | `{input(lead vocals), f0_model, note_model, beat_model?("none": no beats), bpm?}` | `{f0:{hop_ms,cents,rms_db}, notes:[Note without line/token], bpm?, beats_ms?, talk_ms?:[[start,end]]}` (`talk_ms`: the periods of speech or rap rather than singing; null when there is no detection model) |
| split_voices | `{input(all vocals), out_dir, model?, expected?}` | `{files:{male,female} or null, shares}` null if it is no duet of a man and a woman |
| split_duet | `{input(all vocals), lead, out_dir, model?, spots?:[ms], expected?}` | `{files:{1,2} or null, shares, breaks:[ms]}` two voices without names, null if nobody sings a second melody in the lead; from each of `breaks` on they may have changed places |
| detect_language | `{input}` | `{lang, confidence}` |
| unload | | Frees VRAM |

Only one model family stays on the GPU at a time. On OOM, first retry with smaller chunks, then return an error. **Never terminate other programs to free VRAM.**

## 6. Frontend
Svelte 5 (runes) + TypeScript + Vite, SPA. Routes and the app shell are in `web/src/app`, shared components in `web/src/lib/ui`, the API client in `web/src/lib/api`, state in `web/src/lib/state`, interface text in `web/src/lib/i18n`. The design rules are in [DESIGN.md](../DESIGN.md).
The stage engine interface is `web/src/stage/engine/types.ts`: `BrowserEngine` (WebAudio + AudioWorklet + WASM) and `NativeEngine` (sends commands to the server) implement the same interface.

## 7. Clocks
The client sends `Ping` every 5 seconds and estimates the clock difference to the server from the sample with the smallest RTT. The stage is the authority on the playback position and reports `Position` every second. Other devices derive the position from `Transport`.

## 8. Building
- How to build: see [INSTALL.md](INSTALL.md#building-from-source).
- Only change the folders you are responsible for. Put new external dependencies in your own Cargo.toml.

## Additional decisions (2026-12-23)
- `Chart.offset_ms` is the overall offset the user has set. Actual time = saved time + `offset_ms`. It must be added to lyric lines, words, notes and `beats_ms`; the saved values do not change. `Scorer` adds it to the notes itself, so callers must not add it first.
- Subtract `BleedCanceller::latency_ms()` from pitch timestamps. Every frame must go to `Scorer`, including frames without sound.
- `LiveScore.last_line` and `techniques` contain only new events; `combo` counts notes.
- `ScoreResult.total` counts only the parts that were sung. Leaderboards and personal bests need a minimum `coverage`.
- **`Part::All` on a song with parts** (one person sings a duet, or everybody shares a microphone): one voice can only sing one line at a time. Lines of different parts are rivals when they overlap for at least 35% of the shorter one and their notes differ (octaves do not matter) for at least 25% of what the shorter one sings meanwhile. Of rivals only the lines that were sung better count. The others are left out of the total, breakdown, combo, coverage, techniques and `lines`, as if they were not in the chart. When nobody sings, one of them is missed, not both.
  - Every passage is decided by itself. With less overlap both lines count, but a missed note is left out when the singer was on the note of the other line. Unison, songs without overlap and singers with their own part are not affected.
  - Live, `last_line` for a line with rivals comes when the rivals are over, or at its end if it is clear which one is being sung. So it may come later than the line and not in the order of the chart, and a line that was not chosen never gets one. `finish` decides again with everything that was sung.
  - The stage uses the same rule (`Prepared.rivals` in `web/src/stage/chart/prepare.ts`) so that it does not darken notes of the other line. Keep the two in step.
- After changing `kara-dsp`, run `scripts/build-wasm` again.
- `<data>/cache`: the media cache, managed by `kara-media`. The server calls `prune` once at startup and once every day.
- Import order: run `remux_video` first and pass the resulting `zero_s` to `decode_to_flac`. Only then are audio and video in sync.
- `dominant_color` may be `None`; the UI uses a neutral gray by default.
- Thumbnails from online search always get `referrerpolicy="no-referrer"`.
- Local files use `sources.local()`, not `for_url`. The server lets only the owner read them and must check the path.
- Importing from general URLs (anything other than YouTube and Bilibili) is open to the owner only; redirects followed by yt-dlp are not covered by the internal network check.
- `JobState::DownloadingModel`: the state while an import waits for a model download. `progress` is still reported; the UI treats it as in progress.
- `ServerMessage::BadgeEarned { profile, badge }`: the server sends it to the room after saving a performance.
- `Stack::open` must use `AppSettings.library_path`. Song files are always written through `Library::update`; never write `song.json` yourself.
- `sections`, `preview_ms`, and section and audio file times refer to the audio. Do **not add** `Chart.offset_ms` to them.
- For the other endpoints and codes of the server (WS `?client=`, close codes 4400/4401, setup code, `GET /setup`, `/tls`, `/rooms/{code}/chain`, `/performances/{id}/recording`), `crates/kara-server/README.md` is authoritative.
- For the actual interface of `kara-audio`, `crates/kara-audio/README.md` is authoritative (`StageAudio` uses `&self` and also has `unload`, `set_singers` and `finish`; the events also include `DeviceRestored` and `Error`). When the calibration confidence is ≥0.5, the server saves the result in `AudioSettings.round_trip_ms`.
- **Microphone effects `VoiceFx` (kara-core/src/fx.rs)**: replaces `MicConfig.reverb`. Reverb, echo (can follow the beat), three-band EQ, compression, de-esser, pitch correction, harmony and voice change (pitch and formant), with 10 built-in presets. The DSP is in `kara-dsp::voice`, shared by native and browser. Scoring always uses the original voice.
  - WS `set_mic_fx`, `set_mic_gain`: the person who is singing with the microphone or is assigned to it, signed-in members, a stage, and the host of an online room may change them; the server applies `clamped()` first. Changes take effect immediately.
  - When `SingerPrefs.fx` has a value, it overrides the microphone settings while that user sings, and they are restored afterwards.
  - With hardware monitoring, effects that need software monitoring (pitch correction, voice change) are not applied to the dry voice, and the UI must say so. Reverb, echo and harmony still work.

## Playlists and preparing in advance (2026-12-24)
- Purpose: put the songs you want to sing in a playlist the day before, and the system downloads and processes them in the background. The next day, add the whole playlist to the queue.
- `GET·POST /playlists`, `GET·PATCH·DELETE /playlists/{id}`, `POST /playlists/{id}/items {song_id, key?}`, `PATCH /playlists/{id}/items {order:[id]}`, `PATCH·DELETE /playlists/{id}/items/{item}`. Guests can only see shared playlists.
- `POST /import/resolve {text}` → `SearchHit[]`: expands several links in one text, or a YouTube/Bilibili playlist (at most 200 songs), or an album or playlist of a music server, for the user to select from.
- `POST /imports/batch {items:[ImportRequest], playlist_id?}` → `ImportJob[]`. One song failing does not affect the others.
- WS: `enqueue_playlist`, `playlist_changed`.

## Song file `.kara`
- ZIP (FLAC, MP4 and JPG are not compressed again; supports ZIP64; can be downloaded while it is being produced). Contents: `manifest.json` (`format: 1`, product version, creation time, playlist name, size and SHA-256 of every file) and the complete song packages under `songs/<number>/` (without `work/`, performances, who added the song, or local paths). One file can hold one song or a whole playlist.
- Songs can be sung right after import, with no models and no network.
- `POST /songs/export` (ExportOptions) → `{download_url}`; `GET /exports/{id}` streams the download and supports Range; the file name is "Artist - Title.kara".
- After uploading a `.kara` with `POST /uploads`: `GET /archives/{upload_id}` → `ArchiveInfo`; `POST /archives/{upload_id}/import {indexes, on_duplicate, playlist_name?}` → `Song[]`. Large files are uploaded in parts and can be resumed.
- Security: only file names on the allowlist are accepted, which guards against path traversal, zip bombs and oversized files; SHA-256 is compared file by file; media is checked with ffprobe; JSON goes through the normal validation; everything goes to a temporary folder first and moves into the library only when all checks pass.

## The queue in full (2026-12-24)
- Add to the queue, play next, play now (`play_now`), add a whole playlist, drag to reorder, move to the top, delete, shuffle, clear, undo (`undo_queue`, keeps 20 steps), pause requests (`lock_queue`), fair rotation, a limit per person, whether duplicates are allowed, and who may do each action (see below).
- **Permissions in the party rules**: `PartyLevel = owner | members | everyone`, one for each action, `members` by default; "Sing once" and "I'll sing" are `everyone`.
  | Field | Covers |
  |---|---|
  | `can_skip` | Skipping someone else's song, `seek`, `restart`, `set_loop`; also needed when `play_now` would cut off someone else |
  | `can_insert` | Play next (`next`), `play_now` |
  | `can_reorder` | `move_item`, `shuffle_queue` |
  | `can_control` | Other people's songs: pause, resume, key, speed, volume, fill in lead vocals, and `update_item` (including queued songs and their singers) |
  | `can_sing` | `sing_now`: take over the current song or join in. `everyone` by default |
  | `can_once` | Adding songs with `temporary: true`, which are deleted after they are sung; searching, reading links and uploading. `everyone` by default. Anyone who has `can_import` can do this too |
  | `can_import` | Adding songs that stay in the library, `.kara` files, and keeping a song that was added for one time |
  | `can_clear` | `clear_queue`, deleting songs that others requested |
  | `can_lock` | `lock_queue`. While requests are paused, these people can still request songs, but guests never can |
  - Always allowed: the owner, a stage on the host that is not signed in, and the host of an online room (the person who created it, whenever they are in the room). A stage signed in as a member has the permissions of that member.
  - People can always adjust, skip and delete the songs they requested or are singing; moving them to the front still needs `can_insert`.
  - Undoing someone else's action needs `can_reorder`, and also `can_clear` if it involves a deletion. Undoing your own is not restricted.
  - `sing_now {replace}`: the sender goes on stage. `replace` is a part: the sender takes over from that person and the microphone stays where it is. `null` joins in, up to 4 people. Only in the `ready` and `singing` phases of the local room. Returns `unauthorized` when not signed in; has no effect when already singing. People with their own assigned microphone or a phone microphone use that one.
  - A microphone on the host that is assigned to someone who is not singing right now is given automatically to whoever is singing. Two microphones can be passed around without changing any settings.
  - The old names `guests_can_skip/import/insert/reorder/control` can still be read (settings file, `PATCH /settings`, room state): `true` is `everyone`, `false` is `members`. Responses use only the new names.
- `party.start_countdown_s` (0–15, default 4): how many seconds to count down after loading before the song starts. 0 means no countdown: it stays in `ready` until someone sends `play`. Changing the setting during a countdown restarts the countdown.
- With native audio, a song whose first line starts within 4 seconds begins at a negative `transport.position_ms`, so that there are always 4 seconds to get ready. Lyrics and pitch already move; the sound starts at 0.
- `party.host_name` (at most 40 characters, the product name by default, blank restores the default): also in `ServerInfo.host_name`, and it is the `Room.name` of the local room.
- `party.singer_defaults {guide_level, fill_in}`: the initial values for new accounts and new guests; existing people are not affected. When someone without personal settings sings, the lead vocal volume and fill-in also start with these values.
- `party.stage_tuning`: what happens to a lead vocal volume (`mix.lead`) or fill-in changed on the stage with `set_mix` or `set_fill_in`. `person` (default): it is remembered for the singers of that song and used again the next time they sing, until they change their personal settings; everyone else keeps their own. `stage`: the last change applies to everyone's songs, and personal settings are not used.
- `party.reactions` (`off | float | full`, default `full`; missing in older files means `full`): emoji that phones send to the stage. `off`: nobody can send them. `float`: the stage shows only floating emoji. `full`: it also shows the large effect when many people send the same one. The server does not distinguish `float` and `full`; the stage does. Everybody reads it from `Room.party.reactions`.
  - `QueueItem.reactions` (default true) lets singers turn them off for their own song, with `enqueue {reactions}` or `update_item {reactions}`, also while it is being sung. `update_item` permissions apply. It has effect only in `ready` and `singing`.
  - WS `reaction {emoji}`: `emoji` is one of `clap, fire, heart, laugh, party, cry, like, rock, star` (`REACTIONS` in kara-core); anything else returns `invalid_input`. Reactions that are switched off, or sent faster than 8 per second for each member (bursts of 12), are dropped without an error.
- `party.max_song_minutes` (5–30, default 30; missing in older files means 30): the longest song people can request or import. Accounts with the `owner` role are exempt. 30 minutes stays the limit of the decoder for everybody. Two seconds of tolerance are allowed because sites round the length.
  - `enqueue` and `POST /imports` with a `library` source: refused with `song_too_long` (409), `limit.max` is the number of minutes. `enqueue_playlist` skips such songs and fails only when all are too long.
  - `POST /imports` and `/imports/batch` with other sources: the length is read before the download, so the job ends as `failed` with the same error. `ImportRequest.max_minutes` is filled in by the server; a value sent by the client is not used. A retry uses the limit of the person who retries.
  - Everybody reads it from `Room.party.max_song_minutes`, so the app can disable search results that are too long.
- `party.max_queue` (1–200, default 20, null is no limit; missing in older files means 20): how many songs can wait at once, songs still being prepared included. `party.max_list_songs` (1–50, default 5, null is no limit): how many songs one list can add to the queue at once; `POST /imports/batch` with more requests for a room returns 400. The owner is exempt from both. Everybody reads them from `Room.party`.
- `party.keep_requests` (default false; missing in older files means false): when a one-off song (`Song.temporary`) has been sung, it stays in the library and its scores are recorded, whoever requested it. When it is off, one-off songs are deleted a day after they were last in the queue or sung. Songs that are removed or skipped before the results are always one-off.
- Singers, key and speed can be set for each song.
- `Room.history`: songs that were sung or skipped. They can be added to the queue again or saved as a playlist (`save_queue`).
- The queue, the history and the current song are all stored in the database and restored after a server restart (the current song from the beginning, paused).
- The UI shows: total duration, expected start time of each song, who requested it, and whether it can be sung yet.

## Simple mode and play once (2026-12-24)
- `settings.import.mode` (`full` by default): `simple` makes every new song simple, whatever the request asks for. It is a setting of the host for computers that cannot run the models. People who request songs do not choose a mode.
- `ImportMode::Simple`: runs no models. The steps are only Fetch → search for lyrics → Package. For songs that cannot be recognized or do not need scoring.
  - Lyrics are only used if they are synchronized by line or by word and their duration matches; the times of the source are used directly. If there is only plain text, it is shown as static lyrics that can be scrolled. If there is nothing, only the video plays. The user can adjust the overall offset or choose other lyrics.
  - Key change, speed change, microphone effects and recording work as usual. The lead vocals/instrumental volumes are not available (nothing was separated), pitch and score are not shown, and the song does not enter leaderboards.
  - The library marks it "Simple". It can be upgraded to Full later with `reprocess`. A Full song can also be added to the queue without scoring this time (`QueueItem.scoring=false`).
- `ImportRequest.temporary=true` (**play once**): search for online videos directly on the screen for adding to the queue and put one in the queue, without adding it to the library first. The page always asks for `full`. The song can be sung as soon as enough is downloaded to play. Songs with `Song.temporary` do not appear in the library or count in statistics. Their files are deleted once they have left the queue and the history (kept for 24 hours so they can be requested again). `PATCH /songs/{id} {temporary:false}` = "Keep in library".
- Songs are normally added to the queue from the library; "Add song" is always kept.
- `ImportJob.mode`, `temporary`: the interface uses them for its labels. `POST /imports/{id}/retry` can carry `{mode}` to run again in the other mode (for failed and finished jobs); `stages` lists only the stages that apply.

## Compute host (2026-12-24)
Scenario: the laptop at the party has no graphics card and is connected to the speakers, microphones and screen. A computer at home with a graphics card runs the models.
- The on-site computer runs **its own** server (rooms, queue, phone remotes, playback, microphones and scoring are all local, so the network does not affect latency). Only imports that need models are handed to the computers in `ModelSettings.compute_hosts`.
- Pairing: the compute host turns this on under "Settings → Other computers" and creates a one-time 6-digit pairing code (valid for 10 minutes, void after 5 wrong attempts). The on-site computer enters the address and the code and receives a long-lived token in return (only its hash is stored; it can be listed and revoked; its permissions are limited to compute jobs and authorised playlists, and it cannot read accounts, settings or recordings). Off by default. Only https or Tailscale/private network ranges are accepted.
- API (`/api/v1/compute`, authenticated by token): `POST /pair`, `GET /status` (name, version, GPU, number of queued jobs), `POST /jobs` (ImportRequest; upload files first with the resumable endpoints below), `GET /jobs/{id}`, `GET /jobs/{id}/events` (SSE, can be resumed), `DELETE /jobs/{id}`, `GET /jobs/{id}/archive` (`.kara`, supports resuming with Range), `GET /playlists`, `GET /playlists/{id}/songs` (for library sync, with a fingerprint), `GET /songs/{id}/archive`.
- On-site side: import jobs appear in the local progress list as usual (`JobState` follows the remote state, and the list shows which computer is processing). When a job is done, the `.kara` is downloaded and imported into the local library. Lost connections are retried and resumed automatically. When the compute host cannot be reached, the user can choose to wait, to use simple mode, or to use the local light tier. Songs already on this computer are not affected.
- **Sync before leaving home**: choose a playlist from the compute host and "Download all to this computer". Shows the total size, can be resumed, skips songs that are already there.
- Jobs on the compute host are cleared after 24 hours, unless the other side chooses to keep the song in the host's library too (kept by default, the owner can turn this off).
- Alternative: the on-site computer can also just open a browser and connect to the server at home (BrowserEngine handles sound on site), but this needs a connection throughout and https, and video and instrumental all go over the network. The interface must explain the difference and recommend the former.

- Additions: files start with `POST /compute/uploads` and are resumed with `GET·PUT·DELETE /compute/uploads/{id}`; sending `POST /compute/jobs?key=` again with the same `key` does not create a duplicate; `POST /compute/jobs/{id}/info` adds song information; with `DELETE /compute/pair` the on-site computer revokes its own token. Applying lyrics and corrections are not sent to the compute host; reprocessing is, see below.

### Compute host: owner endpoints (for the interface, normal sign-in and owner only)
The types are in kara-core `import.rs`: `ComputeStatus`, `ComputePlaylist`, `ComputeSync`, `ComputeShare`, `ComputeClient`; `JobState::WaitingForHost`, `ImportJob.host`.
- On-site computer: `POST /compute/host {url, code?, for?, download?}` → `ComputeStatus` (wrong or expired pairing code = forbidden, unreachable = offline). With `process` it adds a computer; the same computer under a new address replaces the old entry. At most 8, otherwise `invalid_input`. `GET /compute/hosts` → `ComputeHostState[]` (`url`, `name`, `jobs` = songs it is processing for this computer, `status`; no tokens). `DELETE /compute/host?url=` removes one; without `url` it removes all of them. Removing also revokes the token on the other side if it can be reached. `GET /compute/host` still returns only the first one; `GET /compute/host/playlists` → `ComputePlaylist[]`; `POST /compute/host/sync {playlist_ids}` (also used to resume), `GET` (→ `ComputeSync | null`), `DELETE` (stops and keeps the songs already downloaded).
- `models.prefer_hosts` (one switch for all of them) is set with `PATCH /settings`. PATCH can remove or reorder `models.compute_hosts` but not add to it: every `url` must already be paired, and a missing or empty token keeps the old value.
- Older settings files, backups and PATCH requests with a single `models.compute_host` are still accepted: it becomes a list of one, and its `prefer` becomes `prefer_hosts`.
- Compute host: `GET`, `PATCH /compute/share {enabled?, process?, library?, keep?, playlists?}`, `POST /compute/share/code`, `DELETE /compute/share/clients/{id}` → all return `ComputeShare`. When `enabled=false`, all token endpoints refuse every request.
- `POST /imports/{id}/retry` also accepts `{local:true}`. A job in `waiting_for_host` can also carry `mode` or `local`, matching "wait, Simple mode, Process here". A job already sent to the remote side must be cancelled there too.

## Sharing work between computers (2026-12-24)
Each computer decides two things for itself: whether songs are stored on this computer or another one (`AppSettings.library_host`), and whether new songs are processed by this computer or another one (`models.compute_hosts`). The two can be the same computer, different computers, or both stay on this one. Any number of computers works. Singing, microphones and scoring always happen on the on-site computer.
- `for` in `POST /compute/host` is any combination of `["process","library"]`; if omitted, it is `["process"]`. If the same address has already been paired for the other purpose, `code` can be omitted and both purposes share the token.
- On the sharing side, `process` and `library` are opened separately; a purpose that is not open returns `feature_disabled`. `library` opens all songs that are not temporary, so it replaces the selection of playlists.
- Songs that have not been downloaded yet are listed in the on-site library with `Song.away=true`: `playable=false`, no audio files, lyrics or video. Adding one to the queue downloads it first and then puts it in the queue automatically, keeping the key, play next and singers chosen at the time. `download=all` fetches all songs in the background.
- Songs added after connecting are sent to the library computer automatically. For songs that were there before connecting, the owner has to press send (`POST /compute/library/sync {older:true}`).
- A download job is a normal `ImportJob`; `library_song` is the song to download, and the queue and the import page use it to show "Downloading". When the library computer cannot be reached, the state is `waiting_for_host` and the job continues automatically once it is back; it cannot switch to simple mode or be processed on this computer.
- Conflict rules: if both sides changed a song, this computer's version is kept; a song that is playing is not replaced; after its files on this computer are deleted, a song goes back to `away`; if a song is deleted on the library computer, it is kept here if it was downloaded and removed from the list if not.
- The library computer can also set its own `compute_hosts` and pass new songs on. `ComputeStatus.path` lists the computers on the way. Requests carry `via` and pass through at most 4 computers; pointing back to itself returns `invalid_input`, forming a circle returns `conflict`.
- On-site side: `GET`, `DELETE /compute/library`, `POST /compute/library/sync`, `PATCH /settings {library_host:{download, keep_gb}}`. Sharing side (token): `GET`, `POST /compute/songs`, `GET /compute/songs/{id}/archive`, `/cover`, `POST /compute/songs/{id}/confirm {title, artist}`.

### Several computers processing new songs (2026-12-25)
- A song is never split. It goes to one computer, chosen when a place is free: the one with the lowest load for its size first, then the higher tier, then one with a GPU, then the order in the list. Load counts the songs sent from here and the work of others (`ComputeStatus.busy`, without jobs that wait for a decision about models; `queued` for older versions). `parallel` is how many songs it processes at once. When all are busy, songs wait on this computer (`queued`, no `host`) instead of piling up on one of them. Songs requested for a room go first, and only wait for other songs requested for a room. After 30 seconds a song may also join the queue of a computer that is busy with the work of others.
- With only one computer nothing changes: its status is not asked before sending, and up to 4 songs are sent at once.
- A lost connection first resumes on the same computer. After 45 seconds, or at once if the pairing was withdrawn or the computer was removed, the song starts over on another one that can be reached, and the first one is told to cancel as soon as it answers (`DELETE /compute/jobs?key=` when the job id never arrived). If no other computer can be reached, the rules for one computer apply: wait, and for songs requested for a room process here.
- `ComputeStatus.hosts` lists every computer that new songs may be passed on to. `path` only goes further than the first computer when there is exactly one next step.
- `GET /compute/host/playlists` returns the playlists of all computers, with `host` as the name.

### Reprocessing on another computer (2026-12-31)
`POST /songs/{id}/reprocess` follows the same choice as new songs. It goes to another computer when this one cannot do it or `models.prefer_hosts` is on; otherwise it is done here. A Full song that this computer can process goes out only if the voices are separated again.
- The recording of the song is sent with `ImportRequest.again=true`, its title, artist, `duet` and, unless `stages` contains `lyrics`, its lyrics. The other computer ignores a copy it already has and does not keep the result.
- The job carries `song_id` from the start. While the other computer is away it is `waiting_for_host`, and it goes on by itself. Until the result is there, the song stays as it was; reprocessing it again, applying lyrics and corrections return `conflict`.
- The result replaces the files under the same id. Title, artist, tags, source, video, cover, play count, scores, translations and readings written by hand stay. If only the voices were wanted, lyrics and notes stay as well. A song that is playing is replaced after it ends.
- `POST /imports/{id}/retry {local:true}` does it here; `mode: "simple"` returns `conflict`. Without models here and without another computer, `reprocess` returns `model_missing`.
- `again` is ignored in `POST /imports`. A computer with 0.3.4 or older does not know it and may return the copy it already has.

### Limiting downloaded songs (2026-12-25)
`library_host.keep_gb` (number of GB, `null` or missing = no limit) applies only with `download=on_demand`. It is 20 when a library computer is newly connected; installations that already used one keep no limit. `ComputeLibrary.used_bytes` is the space taken by songs that the library also has.
- It is checked after a download and every hour. Files are removed until the total is under the limit, starting with the songs sung longest ago; for songs never sung, the time of the download counts. The song goes back to `away`, as if it had never been downloaded. Play counts, scores, favorites, playlists and recordings stay. A recording that is mixed with the song's accompaniment when played needs the song to be downloaded again.
- Never removed: songs in a room (current, queued, restorable with undo, or sung in the last hour), played or downloaded recently, with a running job or an open question, changed on this computer, waiting for a newer version, being processed on the library computer, missing from the library, or not confirmed to be the same as the copy there. The list of the library is read again before each removal, so nothing is removed while it cannot be reached.

## Lead vocals separated as backing vocals (2026-12-24)
The separation model sometimes puts lines of the lead vocals in the backing track. Those lines then have no pitch and no lead vocals to guide the singer. Before the melody analysis, each line is checked using the times of the lyrics: when a proper lyric line (not one marked as backing vocals) is mostly silent in the lead track but has sound in the backing track, that stretch is moved back to the lead track, with a 30 ms fade in and fade out at the ends. A failure only logs a warning and does not stop the song from being finished.
- Songs processed earlier only get this after their melody is analysed again.
- When two people sing different melodies at the same time, there is still only one pitch line, unless the song is split as described below.

## Duets of a man and a woman (2026-12-25)
The karaoke model leaves two equally loud singers together in the lead. With the optional model `bs-roformer-duet-sucial` (task `separation.voices`, 527 MB, needs a graphics card, no commercial use) a duet gets two more stems, `song.stems.male` and `song.stems.female`. Together they are the vocals.
- Twelve excerpts decide first, which costs other songs a few seconds once. The result is in `work/voices.json`. The stems are packed in archives and deleted or made again with the other stems.
- Lines without parts get one: `a` is whoever sings first, `b` the other one, `all` both. `song.parts` is then 2. Parts from the source of the lyrics or from a person are never changed; only the stems are matched to them.
- Notes come from the stem of the singer. In an `all` line each part keeps its own notes, so `Note.part` can be `a` or `b` in a line that is `all`; it is `all` where only one of the two has a melody. `Part::All` in the scorer then takes the melody that is sung better. A relay and `Song.difficulty` use the part with more notes in the line (`Chart::one_voice`).
- **Different words at the same time**: lines of different parts may overlap. Every part gets a path of its own in the alignment. If a line cannot be found, it stays where the source has it, with a low confidence. In overlapping lines without separate stems nobody can say whose the melody is, so the notes have a confidence below 0.1 and are not scored. Lines without parts are not guessed.
- `Transport.guide_voice` (`male`, `female`, or null for all) and `set_guide_voice {voice}` (same rights as `set_mix`): the guide is only this voice, at the volume `mix.lead` and without the backing vocals. It is reset with the next song and ignored by songs without these stems.
- `Song.duet` (`PATCH /songs/{id} {"duet": true|false|null}`): a person says whether it is a duet; null leaves it to the program. `false` removes the stems and the parts that were given. It takes effect with `POST /songs/{id}/reprocess {"stages": ["align", "melody"]}`.
- `Song.duet_model` and `SongReview.duet_model`: id of the model that could split this song but is not installed. Only set if there is a hint (parts or overlapping lines in the lyrics, several artists, or `Song.duet`) and the computer has a graphics card. Nothing waits for it. After installing it, the same `reprocess` splits the song and clears the field.
- With neither duet model installed, the field names the one for a man and a woman: most duets are theirs, and it also knows who is who. It names `melband-roformer-duet` once that model has listened and found no man and woman.
- Neither model is in the download plan or in `unused`.

### Two singers of the same sex
The optional model `melband-roformer-duet` (task `separation.duet`, 630 MB, needs a graphics card, no stated license) separates any two voices, but it does not know whose they are, and after a long solo the voices may come out exchanged.
- It is only tried if no man and woman were found and there is a hint, see above. It then listens to at most twenty excerpts of the lead, without harmonies, and separates the whole song only if two different notes are sung at once in them. The result is in `work/pair.json`, the voices in `work/voice-1.flac` and `work/voice-2.flac`. They are not in `song.stems`, so there is no guide voice to choose and archives do not contain them.
- Parts from the source of the lyrics or from a person are kept. For each of their lines the voice in which it is found more clearly gives the notes.
- Without such parts nobody is guessed: lines are `all`. Only lines with different words at the same time get `a` (whoever starts) and `b`, each with its own times and notes. A voice keeps its part in later overlaps for as long as it is certainly the same one; otherwise the next overlap starts with `a` again. `song.parts` is 1 if there is no such overlap.
- An `all` line has notes for `a` and `b`, as with a man and a woman, if both are about equally loud and sing different notes. A quieter second voice is a harmony. Without a part line near it, `a` and `b` name no person.
- Notes away from the lyrics (`Note.line` is null and no line covers them) stay in the chart but are not shown and not scored: they are mostly chopped vocals used as an instrument. If the song has no lyrics, or some lines have no time yet, all notes count (`Chart::has_words`).
- If it is not clear whose line it is, the notes of an overlap have a confidence below 0.1 and are not scored.

## Japanese readings chosen by listening (2026-12-25)
Furigana and romaji come from a dictionary, which gives the everyday reading: しゅんぷう for 春風, sung はるかぜ. After the first alignment the possible readings of each word are compared with the lead vocals, and one that clearly fits better replaces the dictionary's; the lyrics are then aligned once more.
- Candidates are all dictionary readings, readings of its single kanji and a list of readings that only songs use (`kara_lyrics::sung`). Two models have to agree; with one of them the bar is higher.
- Readings from the lyric source and readings typed by a person (`work/readings.json`) are never changed. In a song that was edited before that file existed, a line whose readings differ from the dictionary's is left alone.
- Songs already in the library get this when their lyrics or their timing are processed again.
- Mandarin only gets better rules: comparing polyphones by ear found nothing on the songs it was tried on that was not wrong.

## Lyrics of short versions and missing lines (2026-12-24)
- When the recording is a short version and only the lyrics of the full version can be found, what was heard is used to find which lines are sung. The other lines are left out of the song. This also works when the recording starts in the middle or has a part cut out; the lyric source's times are converted separately for each part.
- When the alignment model puts a line in the wrong place, the lyric source's time is used only if the lines before and after it match the lyric source's times. Lines at the beginning and end have only one side to compare with, so at least three of the four nearest lines must match, and the gap must be at most 15 seconds.
- When the vocals cannot be understood and lyrics are matched by where singing starts and stops instead, and another source has lyrics in a gap where there are vocals, those are added.

## Queue error codes, party rules and playlist covers (2026-12-24)
- Error codes: song already in the queue `queue_duplicate`, limit per person `queue_limit`, queue full `queue_full`, requests paused `queue_locked`, song not finished `song_not_ready`, room full `room_full`. The HTTP status is 409 for all of them. `conflict` is used only for real version conflicts.
- `Room.party`: the party rules, broadcast with `room_state`. When the settings change, all rooms are updated at once.
- `Playlist.covers`: the covers and main colors of the first four songs. Both the list API and the content API provide it.

## Files without song information (2026-12-24)
For example, the file name is `audio.mp3` or `aaa.mp3` and there are no tags.
1. Use, in this order: what the user entered → the file's tags → the video title → a meaningful file name. `audio`, `track 01`, `錄音`, names made only of digits and gibberish names count as no information and are not used for searching.
2. If the song is still unknown, separate and transcribe as usual, then look it up from a few lyric lines the model heard (with sources that support searching by lyric content; only a few short phrases are sent, no audio is uploaded), and confirm by checking the whole song. The information is filled in automatically only if it passes this check. Otherwise it is only listed as a suggestion.
3. When unsure, set `ImportJob.needs_info` (at most 5 suggestions). The job does not stop: it finishes with the transcribed lyrics first, and the song can already be sung.
4. The user picks a suggestion or types their own → `POST /imports/{id}/info {title, artist, lang?, lyrics?}`: only lyric search, checking, alignment and packaging run again. Separation and pitch do not. `{dismiss:true}` means keep things as they are. The same can be done from the song information page after the song is finished.

## Version checks for lyrics and notes (2026-12-24)
- The version is a hash of the content of `chart.json`. If the content does not change, the version does not change: `Library::chart_revision(id) -> Result<(Chart, String)>`.
- `Pipeline::save_chart_if(chart, expected: Option<&str>) -> Result<(Arc<Song>, String)>`: returns `conflict` if the version differs, and the new version on success. There is no check when `expected` is None. `save_chart(chart)` is the same as no check.
- REST: the responses of `GET /songs/{id}/chart` and of `PUT` both carry an `ETag`. `PUT …/chart`, `POST …/conflicts/{cid}` and `POST …/lyrics/apply` all accept `If-Match`: if it differs from the current version they return 409 `conflict`, write nothing and create no job. There is no check when it is absent or `*`. When there are no lyrics yet, the version is an empty string (`If-Match: ""`). The response to resolving a conflict also carries an `ETag`, which is the new version after the write.
- If a job that replaces lyrics was given a version, it checks again before every write of the lyrics. If somebody saves while it is running, the job ends as `failed` with error code `conflict` and the other person's content is kept. At that point the lyrics may already have been replaced but not yet aligned. Retrying the same job still fails; it has to be applied again with the current version.
- `Pipeline::resolve_conflict_if(song_id, conflict_id, use_heard, expected) -> Result<(Vec<LyricConflict>, String)>`, `Pipeline::apply_lyrics_if(song_id, choice, requested_by, expected) -> Result<ImportJob>`.
- The web editor sends the version for all three actions. On a 409 it lets the user choose between keeping the other person's content and overwriting it. Overwriting applies only to the version shown on the screen; if somebody saves again after that, it asks again.
- Import stages, adjusting the time offset and resolving conflicts also change the version.
- Lines that are not timed yet (`start_ms` and `end_ms` both 0) can be saved together with timed lines, so the timing can be tapped in over several sessions.
- After saving, `readiness.lyrics`, `timing` (counts only when every line has a time) and `melody` are recomputed from the content.

## Phone microphones sent straight to the host (2026-12-24)
When the host uses native audio, phones in the local room send uncompressed sound straight to the host: `GET /api/v1/mic?client=<same reconnect code as /ws>` (WebSocket). Stages that play in the browser and online rooms still use WebRTC.
- Flow: the phone sends `{"type":"hello","version":1}` → the host replies `{"type":"ready","mic_id","server_ms"}`. `server_ms` is the audio clock in milliseconds. It is unrelated to `server_time` on `/ws` and is used only on this connection.
- The phone sends `{"type":"ping","t"}` every second and the host replies `{"type":"pong","t","server_ms"}`. This is used to convert capture times and also shows that the phone is still there. After 4 seconds without a message the microphone is taken away.
- Sound is sent as binary messages, little endian: `u16` version (1), `u16` number of samples (1–4800), `u32` sample rate (8000–48000), `f64` index of the first sample, `f64` capture time (in `server_ms`, NaN if unknown), `i16` mono samples. 8 ms per packet is recommended. The index must still advance for sound that was not sent.
- The host sends `{"type":"status","latency_ms","jitter_ms","loss_pct","weak","speaker","muted"}` every second. `latency_ms` runs from capture on the phone to the mixer and does not include the speakers. `weak` is true when more than 4 % of the sound had to be filled in or the latency is over 160 ms.
- Before refusing or ending, the host sends `{"type":"error","code"}`: `unauthorized` (not a currently connected member of the local room), `not_local` (not on the local network), `feature_disabled`, `audio_device_unavailable`, `too_many_microphones`, `replaced` (the same person opened another connection), `invalid`. After `idle` and `restart` the phone can reconnect directly.
- One microphone per person and 8 in total on the host (including those plugged into the host). Sound that arrives faster than real time is dropped.
- The microphone appears in `Room.mics` (`device_id: "external"`, id `phone-<member_id>`) and in `Room.phone_mics`. It is not written to the settings.
- `ClientMessage::SetPhoneMic`: `speaker` is set by the person themselves or by the room host. It is off by default, so the microphone is used only for scoring and recording. When on, the full voice is played at −12 dB; with `MonitorMode::Off` it is still silent. Playing through the speakers applies “Feedback guard” (see below). Only the room host can set `muted`. A muted microphone is neither scored nor recorded.
- `kara-audio`: `Engine::add_external_mic(id, label, part) -> ExternalMic`, `push(samples, rate, Capture { index, at_ns })`. Dropping it removes the microphone. Adding the same id again continues the score.

## Music servers (2026-12-28)
Jellyfin, Navidrome and other servers with the Subsonic API, and Plex can be connected (`MusicServerKind`). Their songs are searched and imported like songs from the web.

- `GET /import/servers` → `MusicServer[]`, for everybody who may request songs from the web. `url` and `username` are filled in for the owner only. The other endpoints below are for the owner.
- `POST /import/servers ConnectMusicServer` → `MusicServer`: signs in, checks the kind of server, then saves. The same server again replaces the sign-in and keeps its id. `DELETE /import/servers/{id}` removes it (and signs out of Jellyfin). `POST /import/servers/{id}/check` tests the address and sign-in (204). At most 20 servers.
- Plex: `POST /import/plex` → `PlexPin`, a code to enter at plex.tv/link. `GET /import/plex/{id}` → `PlexSignIn`; `machines` is null until the code has been entered. Then `POST /import/servers {kind:"plex", pin, machine}`. An address and a token work as well.
- `GET /search?q=&server=<id>` → songs, albums and playlists of that server. A hit with `list` is an album or playlist: send its `url` to `POST /import/resolve` to get the songs. `GET /import/servers/{id}/covers/{cover}` is where `thumbnail` points: the picture is fetched by KeyUp and drawn anew as a JPEG.
- Address of a song: `library://<server id>/<song id, percent-encoded>`, and `library://<server id>/album/<id>` and `/playlist/<id>`. It contains no secret and stays the same when the server is connected again, so duplicates, retries and reprocessing work. `SourceRef.platform` is `jellyfin`, `subsonic` or `plex`. Only addresses of connected servers are accepted (`music_server_gone`).
- `Platform` values that a version does not know are read as `other`. Versions before 0.3.2 cannot read the new values, so `.kara` files and songs handed to other computers carry `local` without the address.
- What is kept: the access token (Jellyfin), a salted hash made from the password (Subsonic) or the token of that one server (Plex), in `music-servers.json` with the same file protection as `cookies/`. The password is used once. No endpoint returns any of it, it is not in the settings or backups, and it is never part of an error message.
- Title, artist, album and year of the server are used as they are; the title rules and the language model are not asked. Synchronised lyrics of Jellyfin and OpenSubsonic servers count as lyrics that came with the file; without them, lyrics inside the file are used.
- The original file is downloaded (at most 2 GiB), not a converted one. Where the account may not download, the file is read through the streaming address, still unconverted.
- Private addresses and http are allowed for exactly the address the owner entered. Redirects to another host, port or scheme are not followed. `import.proxy` is used for plex.tv only.
- With a compute host, this computer downloads the file and uploads it. The other computer does not get the address or the sign-in, nor the lyrics of the server.
- Errors: `music_server_offline` (503, can be retried), `music_server_login`, `music_server_kind`, `music_server_certificate` (400), `music_server_denied` (502: the account may not have the file), `music_server_gone` (404). Certificates that are not trusted are refused.

## Maintenance endpoints for the settings page (2026-12-24)
Owner only unless noted otherwise. For field details see `/api/v1/docs` on a running server.
- Tools: `GET /tools?check=true` (goes online to look for new versions only with `check`), `POST /tools/{id}/update` (runs in the background, progress in `updating`), `POST /tools/{id}/rollback`. `id` is the identifier listed by `GET /tools`.
- Processing options: `GET /models/options` (members; during first-time setup the setup code rules apply) returns `ModelOptions`: the `tier`, `overrides` and `split_backing` that each of the three presets (`fast`, `balanced`, `best`) stands for, the models that can be chosen for each task, and the reason `blocked` for those that cannot. The content depends on the hardware. Choosing a preset means saving these three fields with `PATCH /settings`. When settings are updated or during first-time setup, combinations this machine cannot run, unknown models and models that cannot do the task all return `invalid_input` and are not saved.
- Models: `GET /models/tiers` (members) lists the models used by each tier, the total size and the maximum VRAM. `DELETE /models/{id}/download` stops a download and keeps the part already downloaded.
- Cookies: `GET /import/cookies` returns `[{platform, added_at, signed_in, expires_at}]` (`youtube`, `bilibili`). The body of `PUT /import/cookies/{platform}` is a cookies.txt in Netscape format; only the part for that site is kept, and if there is none it returns `invalid_input`. `DELETE` removes it. The files are in `cookies/` in the data folder. No endpoint returns their content, and they are not included in backups. The old `import.cookies_file` still works and is used only when nothing has been imported.
- Waiting for graphics memory (NVIDIA only; on a Mac nothing waits): when `models.start_vram_mb` is `null`, the threshold is the model's minimum requirement (`vram_min_mb` in `models.json`, or `vram_mb` if absent) plus 768 MB kept for other programs. When it has a value, work starts once that much is available, even if it is below the requirement. After starting, the amount processed at a time depends on the memory available at that moment. This replaces the old `min_free_vram_mb`, which is converted when the settings file is read.
- Storage: `GET /storage` returns `{categories:[{id,bytes}], total, library_free, data_free}`. The web page groups the `id` values into songs, models and tools, recordings, rotating backgrounds, temporary files and other. An unknown `id` counts as other.
- Library: `POST /library/rescan` reads the folder again and returns `{songs}`. It removes only songs that are certain to have been deleted, and also takes them out of the queue of every room. The library folder contains a marker file `.kara-library`: when the folder cannot be read, becomes empty, or another folder takes its place at the same location (for example, an external drive is not connected), all songs are kept. When `library_path` is changed in the settings, the new folder is used as it is.
- When the settings file is damaged, `settings.json.bak` (the content of the last save) is used instead, and the original is kept as `settings.damaged.json`. At startup, unreasonable values are replaced with the defaults. If a custom certificate cannot be read, the settings stay the same and only HTTPS is not turned on.
- Each word in `GET /songs?q=` can be text, pinyin or pinyin initials, zhuyin (ㄇㄅㄔ, ㄇㄛˋㄅㄢ and 末ㄅㄔ all find 「末班車」; tones are ignored, and every reading of a character with several readings counts), romaji, or Korean initial consonants. When only initials are given, they are matched from the start of the title or the artist.
- API tokens: `GET·POST /tokens`, `DELETE /tokens/{id}`; members manage their own. The response of `POST {name, scope, expires_days?}` contains `token`, which is shown only this once. `scope`: `read` can only read and watch, `control` is the same as a member. An owner's token does not have owner permissions either. This needs `features.public_api`; when it is off, all tokens stop working.
- Microphones: the volume is adjusted with the WebSocket message `set_mic_gain {mic_id, gain_db}` (−60 to 24 dB). In `GET /audio/status`, `levels` is the live level of each microphone and `monitor` is the monitoring mode actually in use (everyone can read it; the remote page uses it to explain which effects cannot be heard). When the host does not use the native audio engine, the whole response is null.
- Interface language: `ui.language` (`zh-Hant`, `zh-Hans`, `en`, `ja`); `null` follows the language of the device. It is stored in the browser when nobody is signed in.
- Confirm before adding a song to the queue: `ui.confirm_first`, off by default. Each user can turn it on for themselves.
- Model switches: `models.split_backing` (separating lead and backing vocals) and `models.read_titles` (reading titles with a language model), both on by default.

- Lyric display on the web: `theme.font` is `noto-sans`, `serif`, `kai` or `system` (`web/src/lib/ui/lyricFont.ts`; unknown values use the sans-serif font). Chinese readings are stored in the chart as pinyin and converted to zhuyin only just before display, when `lyrics.chinese_reading` is `zhuyin`. All pages use `readings()` from `web/src/lib/ui/reading.ts` to decide whether to show them.

## Singing languages and the download list (2026-12-24)
Only the models needed for the chosen languages are downloaded. Before any download starts, all items are listed for the user to confirm. The types are in kara-core `settings.rs` and `import.rs`.
- `AppSettings.models.languages: Lang[]`: the default is `zh, ja, ko, en`; `nan` and `yue` can be turned on as well. At least one is needed and duplicates are removed. An empty list or one that contains `unknown` returns 400. Old settings files without this field use the default. `POST /setup` can carry `languages`; without it the default is used.
- `POST /models/plan` (members; during first-time setup the setup code rules apply): `PlanRequest {tier?, languages?, overrides?, split_backing?, read_titles?}`. Fields that are not given use the current settings. It only calculates; it changes no settings and downloads nothing.
- Returns `DownloadPlan {tier, languages, items, free_bytes, unused, defaults}`. `tier` is never `auto`. `items` includes those already installed. `unused` holds the ids of models that are downloaded but not used by this combination. `defaults` is the tier's default model for each task (not affected by `overrides`).
- `PlanItem {id, kind, name, tasks, languages, bytes, approximate, license, commercial_use, homepage, state, progress, error?}`. `error` (`ErrorCode`, also on `ModelInfo`): when `state` is `failed`, it is the reason. When `state` is `downloading` and the value is `file_held`, the file just downloaded is held by another program, usually antivirus software checking it. The server waits and retries by itself for up to about six minutes, and only then fails with `file_held`; the part already downloaded is kept. `updating.phase` in `GET /tools` is `checking` during this time. `kind`: `model`, `tool`, `runtime` (the id is `python-env`). The same model appears only once. An empty `languages` means every song uses it. The sizes of tools and of the Python environment are estimates (`approximate`).
- `POST /models/install {ids}` (owner; also allowed during first-time setup): downloads in the background and immediately returns 202 with the `DownloadPlan` for the current settings. Only the listed ids (1–100) are downloaded, and no other models are added. An unknown id returns 404. If there is not enough space it returns `disk_full` and does not start. Progress comes from `POST /models/plan`. `DELETE /models/{id}/download` can stop models and `python-env`. Approved ids are remembered, so waiting imports can continue after a restart.
- When a language is removed, the interface asks whether to delete the `unused` models. The server does not delete them by itself.
- When an import lacks models, the job stops at `waiting_for_models`, with `ImportJob.needs_models: ModelRequest {items: [{id, name, bytes}], lang, can_use_installed, can_skip, error}`. If `lang` has a value, the song's language is not among the chosen ones. Other songs continue as usual.
- `POST /imports/{id}/models {answer, all?}`: `download` is for the owner only, covers only the items listed by this job, and cannot be combined with `all`. `use_installed` needs `can_use_installed` and `lyrics_only` needs `can_skip`; both have the same permissions as cancelling an import, and with `all` they need a member or above. Returns 409 when the job is not waiting. The job also continues by itself once the items are installed.
- While a job is `waiting_for_gpu`, `ImportJob.gpu: {needed_mb, free_mb, try_smaller}` says how much is missing; otherwise it is null. It is sent again only when a value changes that is shown in GB with one decimal (needed rounded up, free rounded down). Older processing computers do not send it. `try_smaller` becomes true after about a minute, if the models of the `balanced` preset need less; the interface then offers the owner to switch. Nothing switches by itself. The button is `PATCH /settings` with `tier`, `overrides` and `split_backing` of that preset from `GET /models/options`.
- Changing `tier`, `overrides` or `split_backing` also applies to steps that wait for the GPU: they start again with the new models, finished steps are kept. If those are not installed, the job asks as above, songs for a room included.
- `HardwareInfo.recommended_tier` is `max` from about 10 GB of video memory. With 8 GB it is `standard`, because the largest model needs about 5.5 GB free; `max` can still be chosen.
- When online search or reading a link lacks tools, `GET /search` and `POST /import/resolve` return 503 `tools_missing` for the whole request. They attach no partial results and download nothing by themselves. `ApiError.items: [{id, name, bytes}]` lists all tools missing for online import at once (other errors do not have this field). After the owner agrees, call `POST /models/install` with the same ids, and send the original request again once they are installed. Searching only bilibili does not need yt-dlp. A missing FFmpeg returns the same error. uv is downloaded together with `python-env`.
- When only one language is chosen, the language detection model is not needed.
- `ImportJob.notes: JobNote[]`: things the user should know about the processing that do not affect completion. `title_by_rules` means the title did not go through the language model and was only tidied by rules.
- Compute host: `POST /compute/jobs/{id}/models {answer}` does not accept `download` or `all`. The owner of the compute host decides what is downloaded on it.

## Online room management and ICE (2026-12-24)
- `set_member` without `member_id` means yourself. The room host can set `order` and `mic: false` for others, but cannot turn on a microphone for somebody else.
- `remove_member {member_id}`: the person receives `removed_from_room` and cannot join again for five minutes. A guest without an account can still join from another tab.
- `close_room`: online rooms only. Everyone receives `room_closed`.
- `make_main_stage` (no fields): another stage in the local room takes over as the main screen (`Room.host`) and continues playing from the current position. Only a `stage` in the local room can send it; others get `forbidden`. If it is already the main screen, nothing happens.
- When the main screen of the local room disconnects, its place is kept for 15 seconds, and the song stays at the position where it disconnected. If the same reconnect code comes back, it is still the main screen, and the first `position {playing: true}` it reports is taken as correct. If somebody seeks, restarts, pauses or skips during the disconnection, that action takes precedence. A stage newly opened during the disconnection takes over immediately. A stage that was already open has to wait 15 seconds or send `make_main_stage`.
- WebSocket close codes: 4401 sign in again, 4400 Hello not accepted, 4403 removed, 4410 room closed. Do not reconnect automatically after 4400, 4403 and 4410.
- When the number of rooms reaches the limit, `room_limit` (409) is returned. Each person can have at most 5 at the same time.
- `pitch` and `live` sent by the server carry `member_id`; for the host's native audio it is null.
- ICE: configured in `network.ice_servers: IceServer[]`. TURN must have a user name and password. `ServerInfo.ice_servers` contains only the entries that need no password. The complete list is in `welcome.ice_servers` and is given only to people who sign in to an online room with an account or a guest token.

## Invite link and connection check (2026-12-27)
- `GET /link`, `POST /link {download?}`, `DELETE /link` (owner): `LinkStatus {state, url?, problem?, detail?, tool?, changed}`. `state`: `off, needs_download, downloading, starting, ready, failed`. `POST` returns at once; read the progress with `GET`. Without the tool it answers `needs_download` with `tool: PlanItem` (name, size, license, origin) and downloads nothing until `download: true`.
- It needs an open online room (`conflict` otherwise) and refuses an owner's PIN that is too short (`pin_too_short`). It is never started by itself. It ends when the last online room closes, with `DELETE`, or when KeyUp exits; the child process is tied to KeyUp by the operating system.
- `ready` means the server reached itself through the public address. It keeps checking every 30 seconds: `failed` with `url` means the address still belongs to us but does not answer at the moment; without `url` it has given up. After a restart the address is a different one and `changed` is true.
- `POST /link/check` (owner): asks the saved `network.public_url` from this computer and returns `AddressCheck {url, problem?, latency_ms}`. 404 without an address.
- `ServerInfo.own_url` is the saved public address, `ServerInfo.link` the current invite link. Invitations of online rooms use the own address, the link, the https address in use, the https address of the host, then the local network.
- `GET /ping?n=` (anybody) returns `{proof}`, a keyed hash of `n`, so that the server recognizes itself. `GET /speed?bytes=` (anybody, at most 4 MB) returns random bytes for measuring: 10 times in 5 minutes per person, strangers from outside 40 times in 10 minutes together.

## Usage scenarios (2026-12-27)
- `Scenario`: `personal`, `console`, `party`, `friends`, `server`. The settings that belong to a scenario are exactly the fields of `SceneSettings` (`kara-core/src/scene.rs`): first screen, audio engine, monitoring, this computer's microphones on or off, requests by phone, guests, account approval, online rooms, API, LAN, HTTPS, queue order, songs per person, next song on its own, result time. Devices, folders, models, ports, addresses and everything else never change with it.
- `GET /settings/scenes` (owner) returns `Scenes { current, scenes: [Scene] }`: for each scenario what the settings would be after switching (`settings`, `native`), whether it was used before (`used`) and its defaults (`preset`, `preset_native`).
- `POST /settings/scenes {scenario, adjust?, reset?}` (owner) switches and returns `AppSettings`. The settings of the scenario being left go to `AppSettings.scenes`, those of the new one come from there, or from the defaults the first time or with `reset`. `adjust` holds `SceneSettings` fields to change at the same time. Everything is validated first and saved in one file write. The PIN rules of `PATCH /settings` apply when LAN is turned on. Undo is a second switch with the old settings as `adjust`.
- Values that a scenario fixes do not leak into the next one: the headphone monitoring of `friends` is not carried to a scenario with speakers. The value of the last scenario that did not fix it is used, otherwise the default.
- `AppSettings.start` is `songs`, `stage` or `room`: what the host shows when KeyUp is opened on that computer. `ServerInfo.scenario` and `.start` are only filled in for the owner. `scenes` cannot be changed with `PATCH /settings`. Changing only `scenario` with PATCH changes no other setting. Scenario, `scenes` and `start` are not restored from a backup made on another computer.

## Origins, accounts and permissions (2026-12-24)
There are three kinds of origin: the host itself (connected directly from a loopback address), the local network, and outside.
- Reverse proxies: a proxy on this machine is trusted directly. Proxies at other addresses must be listed in `--trusted-proxy` (`KARAOKE_TRUSTED_PROXY`) before `X-Forwarded-For` and `X-Forwarded-Proto` are used. Connections from a proxy that is not listed always count as outside. List only the address of the proxy itself, not a whole subnet: anyone in the list can choose their own source address.
- `--shared-address` (`KARAOKE_SHARED_ADDRESS`): an address shared by many people, such as the Docker gateway or a plain TCP tunnel running on another computer. Connections from these addresses always count as outside, whether they come in directly or through a proxy, and the address is never treated as a proxy. On Docker Desktop, phones at home also appear to be the gateway, so they have to enter the room code too.
- `--untrusted-loopback`: connections from a loopback address count neither as the host itself nor as the local network.
- Invite link: requests through it arrive on a listener of their own (random loopback port, used only by the tunnel), so they never pass for the host or the local network, whatever headers they carry. `outside` is always true, `secure` is always true, and the address is the single `CF-Connecting-IP` that Cloudflare sets; if it is missing or repeated, the visitor is counted together with all others without one. On the normal ports that header is ignored. The listener answers only for the current host name, needs `Origin: https://<host>` where a page sends one, refuses `POST /setup`, and sends HSTS and `noindex`. `GET /info` leaves out the home addresses for people who are not signed in.
- Rate and quantity limits are counted by address, and public IPv6 by /64. When many people share one address (a plain TCP tunnel, `--shared-address`), signed-in people are counted by account, and people who are not signed in share one allowance.

**Rooms**
- Local room: the host itself, the local network, and members and above can enter directly. Outside guests need the room code, otherwise `room_code_required` (403). `GET /rooms/{code}` and the WebSocket use the same rules.
- Looking up a room by its code requires signing in first (a guest is enough), otherwise `unauthorized`. Looking up by room id is limited to people currently in the room, its creator and the owner.
- Room codes always have 6 digits. Old 4-digit codes are replaced at startup, and old QR codes stop working. Wrong room codes are limited to 20 per minute; correct ones are not counted. Outside also has a combined limit (600 in 10 minutes). Strangers are counted separately from devices that have joined before (cookie `kara_device`) or signed-in guests. Members are not affected by the combined limit.
- All rooms receive `host_playing { playing }` when the local room starts or stops playing, so a screen of the host that is in an online room knows that the speakers are in use.
- Every member of an online room plays the music on their own device, so an online room is never in `local` mode: `POST /rooms`, `set_mode` and rooms saved by older versions turn `local` into `turns`.
- `POST /rooms/{code}/pause` pauses the local room without joining it, for people who are in an online room while the host is still playing. The host itself can always do this; other people follow `party.can_control`, or are the singer or requester of the song. Returns 204, or `forbidden` for an online room.
- `POST /rooms/{code}/code` replaces the room code of the local room and returns `Room`. Available to the host itself and to members and above, 10 times in 10 minutes. People inside are not affected and get the new room code from `room_state`.
- A person who loses the connection can come back within two minutes with the original reconnect code and the same account. This does not count as a room code guess, and works even if the room code has been replaced.
- `POST /auth/guest {name?, room?}`: people from outside must include the correct room code, otherwise `room_code_required`. Without `name`, or if it is blank, the name is “Guest 1”, “Guest 2” and so on (the language comes from the first entry of `Accept-Language`, and the web page sends the current interface language; without it, `locale` from the settings is used). It uses the smallest number nobody is using, avoids the names of both guests and members, and does not repeat even when people join at the same time. `GET /auth/guest?room=` returns `{name}`, the name that would be given at the moment. It is only a hint; the conditions are the same as for joining. Guests can rename themselves later with `PATCH /me`, and both the queue and existing scores show the new name.
- **Adding guests on the host for people on site**: `GET /guests` (those who sang most recently first), `POST /guests {name?}` → `Profile`, `PATCH /guests/{id} {name}`. This only creates the guest. It issues no token and does not affect the sign-in of the person operating it. Afterwards put `profile.id` into `singers`; each person has their own microphone and score. Who can use it: the owner, a screen on the host where nobody is signed in, and members when `party.can_control` is not `owner`. Guests cannot. At most 24 at the same time (beyond that, `conflict`). A guest who has not been chosen as a singer and has not sung for 24 hours is deleted. Only guests of this kind can be renamed here. If the same person later joins with a phone, that is a different guest, and the two are not merged.
- `Room.is_local`: this is the host's local room.
- The reconnect code (`/ws?client=`) is only for bringing the same person back: every connection goes by the sign-in at that moment. After signing out or switching accounts, using the same reconnect code creates a new member, and the room host role and the microphone are not kept. The sign-in is checked again at `hello`; if it has been revoked, `unauthorized` is returned. While connected it is checked again every 50 seconds, and the connection is cut after the sign-in or API token expires.
- Signing out is complete only when the server responds (`401` counts too), because only the server can clear the sign-in cookie. Without a response, the web page stays signed in and says that signing out failed.

**Accounts**
- `features.approve_accounts`: new accounts need the owner's approval. On by default for Console and Server, off by default for Personal. Accounts created by the owner need no approval.
- Accounts waiting for approval: `Profile.pending=true`, `role=guest`, with the same permissions as a guest. Actions that need membership return `approval_pending` (403). `PATCH /profiles/{id} {approve:true}` approves (setting `role` also counts as approval), `DELETE` refuses.
- The owner's PIN must have at least 6 characters. This applies when the local network, a public address or Tailscale is turned on, or when the server listens on another address. If it is too short, `pin_too_short` (400) is returned. It applies to first-time setup, changing the PIN, turning on outside connections, and making somebody an owner. An old short PIN can still sign in; `Me.pin_weak=true` is the reminder to replace it. The web interface asks everybody for at least 6 digits when a PIN is set; the server still accepts 4 for other accounts.
- `PATCH /profiles/{id} {pin}` (owner only, in person; an API token cannot do it): sets or replaces the PIN of another account, for people who have none and therefore cannot sign in from outside. The same rules as everywhere (4–32 characters, otherwise 400), and it is never returned. The person is signed out everywhere, their API tokens are deleted and their attempts are no longer locked. Owners return 400, because they change their own PIN with `PATCH /me`; so do an empty `pin`, `pin` together with `reset_pin`, and `pin` together with `role: "owner"`. `{reset_pin:true}` clears the PIN, with the same consequences.
- Entering a PIN: the attempt is counted first, then compared. From the 5th attempt from the same origin, it is locked for 30 seconds, doubling each time, up to 15 minutes. Devices that have never signed in are locked for 1 minute after 10 wrong attempts in total, doubling each time, up to one day, and a restart does not reset this. Home and outside are totalled separately, so people outside cannot keep new devices at home from signing in. Devices that have signed in before (cookie `kara_device`, which cannot be used to sign in) have their own allowance. While locked, `rate_limited` is returned.
- `Me.failed_logins {count, last_at}`: the number of wrong entries since the last acknowledgement. `PATCH /me {failed_logins_seen:true}` clears it.
- After a PIN is changed or cleared, other devices have to sign in again, all of this person's API tokens are deleted, and connections opened with them are cut immediately. A role change applies immediately to open connections.

**Playback and room actions**
- People who only watch (`viewer`, including read-only tokens) can send only `reaction`, `signal`, `ping`, and `set_member` for themselves (without `order`). Every other command returns `forbidden`, including `save_queue`.
- `play` in `ready` needs permission to control this song. In `result` it amounts to skipping somebody else's score, so it needs permission to skip. The same applies to `play_now` when there is a song or a score screen.
- `party.max_per_person`: people who are not signed in are counted by connection and address together, so changing the name does not restart the count. It applies to both members and guests. The owner, the host's screen and the host of an online room are not limited. Songs that are still importing and will be added automatically when finished also count.
- `Profile.queue_limit`: a separate limit the owner sets for one account, replacing `max_per_person`. No value means the general rule, `0` means no limit, and `1`–`99` is the number of songs. `PATCH /profiles/{id} {queue_limit}` (owner only): without this field nothing changes, `null` goes back to the general rule, and guests return 400. It appears only in the `GET /profiles` and `PATCH` responses given to the owner, and in the account's own `GET /me`.
- Going over the limit returns `queue_limit` with `ApiError.limit: {max, personal, name}`: `personal` means this is the account's own limit.
- Switching `party.fair_queue` immediately reorders the waiting songs and sends `room_state` only once. The room host can undo it with `undo_queue`. The current song does not move. Songs set to play next (`next`) and songs that were dragged stay at the position they had. The rest fill the empty positions according to the rule: when taking turns, each step takes the earliest request of the person with the fewest turns so far (the one singing now and those placed by hand also count as a turn); otherwise they go by the time they were added. After a shuffle, it is no longer remembered which songs were placed by hand.
- When a person is removed from the room, their songs that are still importing and due to be added automatically are cancelled too.
- During playback, `pause`, `play` (resume), `set_key`, `set_rate`, `set_mix`, `set_guide_voice` and `set_fill_in` are limited to the singers of this song, the person who requested it, and those allowed by `party.can_control`. Others receive `forbidden`.
- `order` in `set_member`: the room host can change it at any time. Singers can change only their own, and only in `idle` and `result`. People who only watch cannot change it.
- `set_feedback_guard {on}`: the feedback guard. In the local room it is for members and above, in online rooms for the room host or the owner. In the local room it is saved to `audio.feedback_guard` (null is automatic). `Room.feedback {setting, active}` is the current setting and the microphones it is acting on.
- `ImportRequest.enqueue_room`: the sender must currently be in the room (except the host itself), otherwise `forbidden`. It also follows paused requests and the limit per person, and songs being imported are counted. It is checked once more on completion; if the conditions are not met, the song is not added to the queue and the person is told.

**Quantities and space**
- WebSocket: guests get 64 connections per address and 8 per account, members 24 per account. Beyond that `too_many_connections` (429) is returned. Each room holds 200 people, of whom at most 160 are guests. Stages and the owner are not limited.
- Uploads: 1 GB per guest, 20 GB for all guests together, 100 GB for each member and each on-site computer, and no limit for the owner. Beyond that `upload_quota` (507) is returned. The announced part that has not been uploaded yet also counts towards the remaining space, and `disk_full` is returned when there is not enough. An upload that does not announce its length (no `Content-Length`) is counted at the limit for a single file, or at the remaining allowance if that is smaller. Uploads that have not started one hour after being announced, or have made no progress for one day, are deleted. The uploaded file is deleted when the import is finished. People can use only files they uploaded themselves. In 10 minutes a guest can read the content of a `.kara` at most 60 times and import at most 30 times.
- Recordings: 500 MB per guest, 20 GB for all guests together, 20 GB per member. Recordings being received also count. A transfer is aborted after 30 seconds without data. Recordings whose score has been deleted are not kept. A single file over the limit returns `file_too_large` (413), and the same goes for uploads. The owner and the host itself are not limited, but when signed in as a guest the guest limits apply.
- Images: width and height each at most 8192, and at most 160 MB once decoded.
- Pasted lyrics: at most 512 KB. The limits are defined in `kara_lyrics::formats::limits`, and the parser checks the number of lines and the length of each line.

## Rotating backgrounds (2026-12-24)
When a song has neither a video nor a cover, the stage rotates through images and videos prepared by the owner. They belong to the host, not to a song, and are not included in `.kara`.
- Setting `AppSettings.backgrounds: BackgroundSettings { enabled: bool = true, when: BackgroundWhen = no_artwork, seconds: u16 = 20, shuffle: bool = true }`; `BackgroundWhen = no_artwork | no_video` (the latter also uses the rotation for songs that have only a cover); `seconds` 5–120. Fields missing from old settings files use the defaults. Only the owner can change it.
- `BackgroundItem { id, kind: image|video, name, url, width, height, duration_ms: Option, bytes }`, in playback order. The files are in the folder `backgrounds/`. Like song covers, `url` is same-origin and can be used directly as the source of an `img` or `video`. Replacing a file changes its id, so the content never changes. Videos have no preview image.
- Reading returns `Backgrounds { settings, items }`, because `GET /settings` is owner only and the stage needs to get the settings along with the items.
- `GET /backgrounds` → `Backgrounds`, with the same permissions as song covers (signed in, or the host itself); `POST /backgrounds` (multipart field `file`, one file at a time) → the new `BackgroundItem`, placed last; `PATCH /backgrounds {order:[id]}` → `Backgrounds`, which must include all files and returns `conflict` when it differs from the current list; `DELETE /backgrounds/{id}` → 204. The last three are owner only.
- When the list or the settings change, all rooms receive `backgrounds_changed { backgrounds }`. The content is the same as `GET`, so there is no need to read it again.
- Error codes: `unsupported_format` (the content is not one of the formats below, or cannot be read), `file_too_large`, `background_limit`, `disk_full`, `invalid_input` (the video is longer than 30 minutes), `tools_missing` (this format needs FFmpeg to be installed first).
- JPEG, PNG and WebP images and MP4, MOV, WebM and MKV videos are accepted. The format is judged by the content, not by the file extension. Images are scaled down to a long side of at most 3840 and their EXIF is removed (the orientation is kept). At most 500 MB per file and 200 files. Uploads use the existing space reservation, the abort after 30 seconds without data, and the free space check. SVG, GIF and HEIC are not accepted. Videos are always converted to H.264 MP4, without sound and capture information, with a short side of at most 1080. Those that already comply are only copied, not compressed again. Without FFmpeg nothing is downloaded automatically: for MP4 and WebM only the header is checked and the file is used as it is, and other videos return `tools_missing`.
- `POST` responds only when the conversion is finished, which can take several minutes, and only one is converted at a time. If the connection is lost, the work is still completed, and `backgrounds_changed` tells about it. Files are served with Range support and `nosniff`.
- Playback: each image is shown for `seconds` seconds, a video plays to its end before the next item, and a single video loops. Videos are always muted and do not follow the song clock. When the song pauses, the video pauses too. Files that cannot be loaded are skipped. When the list is empty, the original plain background stays.
- There is no rotation when the user's `ui.stage.backdrop` is `color` or `black`. With `prefers-reduced-motion`, items switch without fading in.

## Skins (2026-12-27, requested by the owner)
How to write one is in [SKINS.md](SKINS.md). A skin is an overlay: `UiPrefs` stays the user's own, and turning a skin or one part of it off restores everything.
- `Skins { active: SkinChoice, items: Skin[] }`; `Skin { id, name, author, version, theme: SkinTheme, files: SkinFile[], css, bytes, rev, updated_at }`; `SkinFile { path, bytes, width, height, duration_ms }`; `SkinChoice { id, off: SkinPart[] }`; `SkinPart = ranks | judges | stage_backgrounds | list_background | lyric_font | sounds | colors | song_row | lyrics | pitch | css`. Files are in `<data>/skins/<id>/`.
- Which one: `AppSettings.skin: SkinChoice` is the choice of the host (`PATCH /settings`, owner), part of `settings` in a backup. `UiPrefs.skin: SkinChoice | null` is the choice of one account (`PATCH /me {ui}`): null follows the host, `{id: null}` is always the own look. An id that no longer exists means no skin.
- `GET /skins` → `Skins`, with the permissions of the rotating backgrounds, and so is `GET /skins/{id}/export` → the `.kuskin`. The rest is owner only:
  - `POST /skins` (multipart `file`, a `.kuskin`) and `POST /skins/new {name, author?, theme?}` → `Skin`; `PATCH /skins/{id} {name?, author?, version?, theme?, css?}` → `Skin` (`theme` is replaced as a whole, `css: ""` removes it); `DELETE /skins/{id}`; `GET /skins/{id}/css` → `{css}` as written.
  - `PUT /skins/{id}/files/{folder}/{name}` (multipart `file`) and `DELETE` of the same → `Skin`. The name has no ending; one place holds one file.
- `GET /skins/{id}/at/{rev}/{path}` serves the files, with the permissions of `GET /skins`. `rev` changes with every edit, so the answer is cached for good. An older `rev` answers with the present file. Answers carry `nosniff` and their own `Content-Security-Policy` that allows nothing.
- `skins_changed` on `/ws`, without other fields, when a skin or the choice of the host changes. Read `GET /skins` again after a random wait of up to a second, also after `welcome`.
- Errors: `skin_invalid` (not a skin, or damaged), `skin_newer` (made with a newer KeyUp), `skin_css` (`ApiError.css: CssProblem[] {line, column, rule, text}`), `skin_limit` (50 skins), `skin_sound` (cannot be read, or longer than 10 seconds), besides `file_too_large` and `unsupported_format`. `ApiError.file` names the file inside an imported skin.
- Safety: like `.kara`, with an allow-list of names, checks of size and ratio before and while unpacking, and a temporary folder first. Pictures are drawn again as PNG or JPEG, sounds are stored as FLAC, fonts are only recognized by their first bytes. `style.css` goes through a CSS tokenizer (`crates/kara-server/src/skins/css.rs`), not a search for text; it is served inside `@scope (:root) to (dialog, [popover], [data-safe])`, with `:root` and `html` in selectors rewritten to `:scope`.
- The interface puts its own CSS in `@layer app`, so a skin wins without `!important`. `/settings`, `/login`, `/setup` and `/r/` never load a skin's CSS (`bare` in `web/src/lib/skin/overlay.ts`). Anything that asks for permission or confirms something outside a `<dialog>` or popover needs `data-safe`.
- All looks are read from `skin.look` (`web/src/lib/state/skin.svelte.ts`), never from `prefs.ui`, except where the user edits their own settings. New elements that skins may style get a `data-skin` name, listed in SKINS.md. Names are never renamed.

## Microphone wiring and shared input (2026-12-24)

- `audio.mic_wiring`: `direct`, `channels`, `mixed`, `room`; null means not chosen yet. Only `mixed` and `room` change what the server does. Monitoring, bleed removal and so on are written once by the interface according to the wiring (`web/src/lib/audio/wiring.ts`) and can be adjusted individually afterwards. “Playback only, no mics” is `features.microphone=false` plus `features.scoring=false`; the host opens no microphone.
- `features.phone_mic` (default true): when off, phones cannot be used as microphones and `/api/v1/mic` returns `feature_disabled`. The song being sung keeps them until it ends. Turning off `microphone` disables this as well.
- `room`: `AudioSettings::monitoring()` is always `Off`, whatever the value of `monitor`. With `MonitorMode::Off`, `set_phone_mic {speaker: true}` returns `feature_disabled`.
- `Room.shared_mic`: true for `mixed` and `room`. All singers have the same `mic_id`. Each has their own `Performance` with the same score, and `partners` list each other. `pitch` and `live` are sent only with the part of the first singer. Clients show one score.
- `POST /audio/calibrate` can carry `mic_id` (a microphone in the host's room, including phones). If it does not exist, 404 is returned. When omitted, `input_device` and `channel` are used.
- `audio.screen_delay_ms` (0–1000): moves the video, lyrics and pitch earlier together. `video_offset_ms` moves only the video. The part of `round_trip_ms` above the value reported by the system is taken as the delay of the TV or amplifier, and the lyrics and video are delayed to match.

## Recording consent and deletion, feature switches (2026-12-24)
- Recording happens only when `features.recording` is on and the song's own switch is on for that singer, see “Relay, recordings and video export”. `SingerPrefs.save_recordings` is the default for one's own songs. People who are not signed in are not recorded.
- It goes by microphone: a microphone is recorded only if everyone using it agrees. If somebody who does not agree has no microphone assigned, the whole song is not recorded, because their voice may enter any of them. In online rooms everyone uses their own device and is judged separately.
- Native playback: one file per microphone that everybody using it agreed to. If somebody opts out or turns `save_recordings` off while singing, the file with their voice is deleted and the scores are kept.
- Browser playback: the stage first asks `GET /rooms/{code}/recorded` (the profile ids of the current singers who agree), keeps only the raw microphone sound of these people, and uploads it with `PUT /performances/{id}/recording` after the song. The server checks before and after the upload and returns `forbidden` without consent. People who share a microphone use the same file: `?also=<other performance ids>`, and everyone has to agree. The person signed in on the stage can upload once for the singer within 10 minutes after the song.
- `DELETE /performances/{id}` deletes the score and the recording, `DELETE /performances/{id}/recording` deletes only the recording. The person themselves and the owner can use them. People singing together share one file; when any one of them deletes it, it is removed from everyone's score, and the scores do not change. When a guest's account is cleared, their recordings are deleted too.
- `features.video` off: imports neither download nor keep videos (including jobs already waiting), the stage does not play song videos, and rotating backgrounds show only images; if there are only videos, the list is treated as empty. `GET /backgrounds` still returns the complete list, and the stage skips the videos.
- `features.scoring` off: `scoring` is false for newly added songs and for songs that start, whoever plays them. The score in `POST /performances` is not saved.

## Notices of changed settings (2026-12-24)
- When settings that other pages use change (the content of `GET /info`, the room rules, the settings of the rotating backgrounds), every `/ws` connection receives `{"type":"info_changed"}` with no other fields. Wait a random 0–3 seconds before reading `GET /info`. Read it after reconnecting (`welcome`) as well, because notices missed while offline are not sent again. Changes within one second are combined into one notice. Nothing is sent when private settings change.

## Reinstalling the Python environment (2026-12-24)
- `POST /models/python-env/repair`, no body, owner only. It immediately returns 202 with `DownloadPlan`, the same as `POST /models/install`.
- Progress is in `python-env` of `POST /models/plan`: `downloading`, then `ready` or `failed`. It is also `failed` when the environment is damaged and has not been reinstalled yet. `DELETE /models/python-env/download` stops it.
- Returns `conflict` when a song is being processed on this computer or an installation is running. Returns `disk_full` when there is not enough space, and the old environment does not change. The Light and Off tiers do not use Python and return `feature_disabled`.

## Where the models are (2026-12-29)
All of these are for the owner, and also allowed during first-time setup.
- `GET /models/folder` returns `{path, default_path, fixed, missing, free_bytes, moving, error}`. `fixed`: set with `--models` or `KARAOKE_MODELS`, so it cannot be changed here. `missing`: the chosen folder is not there, for example because the drive is not connected. `moving: {path, progress, cleaning}` while files are being moved, otherwise null; `cleaning` means that the new folder is in use and only the old files are being deleted. `error`: why the last move failed; the old folder is still in use then.
- `POST /models/folder/check {path}` changes nothing and returns `{path, bytes, free_bytes, fits}`. `path` is the folder that will really be used: a `KeyUp` folder is added to a drive or to a folder with other files. `path: null` is the standard folder.
- `PUT /models/folder {path}` returns 202 with the same object as `GET` and works in the background. The files are copied, the server switches to them, and only then are the old ones deleted. It returns `invalid_input` for a folder that cannot be used, `conflict` while something is being installed or moved, and `feature_disabled` when `fixed`. A failure after that, such as `disk_full`, is in `error`. Until the end, installing, deleting and repairing return `conflict`.
- `DELETE /models/folder` stops a move and removes the copies. The old folder stays in use.

## Melody outline, beats and motion in song select (2026-12-24)
- `Song.contour`: 64 characters; the whole song is divided into 64 equal segments. `0`–`z` (base 36) is where the median pitch of the segment lies between the lowest and highest notes of the song, and `.` means no notes. It is null when there is no melody. It is recomputed when the chart changes. For songs imported earlier it is filled in once at startup, together with `difficulty_parts`. The difficulty number does not change, and if it differs from the one calculated from the chart (it was changed by hand), the reasons are not filled in.
- `Chart.downbeats_ms`: the first beat of each bar, from melody recognition. It is empty for songs imported earlier and for songs whose beats the host estimated itself. If `PUT /songs/{id}/chart` does not carry it and the beats have not changed, the original is kept.
- `GET /songs/{id}/beats` → `Beats { beats_ms, downbeats_ms }`, with the same permissions as reading the song, in the time of the original recording, without adding `offset_ms`. It can be cached and supports `If-None-Match`. Both are empty when there is no chart.
- `ThemePrefs.song_row`: how a song looks in the song list on computers and TVs. `tinted` (default), `block`, `number`, `cover`.
- `ThemePrefs.motion`: `full`, `calm`, `off`. null is old data: it equals `off` when `reduce_motion` is true, otherwise `full`.

## Confirming imports (2026-12-24, requested by the owner)
Once the title, artist and lyrics have been found, ask the user to check them roughly before the song is added to the library. **Confirming does not stop processing**: separation, transcription and pitch continue in the background as usual.

- Setting `ImportSettings.confirm: always | unsure | never`, default `always`. `unsure` asks only when `doubts` is not empty.
- `ImportJob.review: SongReview | null` appears as soon as a lyric source is chosen (about 10 seconds), and the same record is updated after listening:
  `{ title, artist, lang, duration_ms, lyrics: { origin, external_id, title, artist, duration_ms, lines, preview: up to 6 lines, has_line_sync, has_word_sync, has_translation } | null, others: LyricCandidate[], guesses: SongGuess[], heard: bool, doubts: Doubt[] }`
- `Doubt`: `title_unsure`, `artist_unsure`, `no_lyrics`, `no_voice` (no voice in the whole song, so language and lyrics are no longer asked about), `length_differs`, `low_match`, `other_version`, `lang_unsure`, `changed_after_confirm`. The page explains the reason in one sentence and shows no percentages. A TV size or shortened version is not a doubt in itself.
- `POST /imports/{id}/confirm { title?, artist?, lang?, lyrics?, candidate?: {origin, external_id} }`: no fields means everything is correct. Only the steps affected by a change run again; separation does not. `POST /imports/confirm { ids }`: confirms several at once and returns the result for each song. Permissions: the person who imported it and the owner.
- After the user has confirmed the title and artist, no later step may overwrite them. If the transcription clearly does not support these lyrics after confirmation, add `changed_after_confirm` and ask again, at most once.
- `Song.confirmed: bool` (true for old songs and `.kara` imports). Unconfirmed songs do not appear in the library, search or random play, only under “Confirm songs” on the import page. They are not deleted when processing finishes, and are still there after a restart.
- **Checking happens only when a new song is added to the library.** Requesting a song that is already in the library has no such step, and neither has `temporary` (play once). A new song requested directly by pasting a link (`enqueue_room`) that will stay in the library goes into the queue as usual and can be sung, while the check waits quietly under “Confirm songs” on the import page. If the person who requested it has already confirmed the title (see the next section) and there is no other doubt, it is added to the library directly. Songs imported by a guest are confirmed by that guest or by the owner.
- This replaces the question screen of `needs_info`. `needs_info` and `/info` are kept for API compatibility, and their content comes from the same data. A remote compute host passes the review back unchanged, and the on-site computer asks.
- The user can enter the **title, artist, lyrics and search keywords** themselves. `POST /imports/{id}/search { query?, title?, artist? }` → `{ candidates: LyricCandidate[] }`: if there is a `query`, it is sent as it is to all lyric sources, without being rewritten by the 2B model; if not, the title plus the artist is used. It only returns results; they are applied with `confirm` once one is chosen. The keywords never become the title. Each source reports failure or rate limiting separately, and does not make the whole search fail. `SongReview.query` carries the keywords used last time, so the user can edit them directly.
- `SongReview.file_name`: the name of a local file, shown to the user as a hint when there is no song information. `first_voice_ms`: the time of the first sung line; the page starts playing from here.
- When models are missing, each song asks only once, and this is remembered after a restart. It asks again only when switching to transcription of the whole song, when a change of language needs another model, or when the user asks for the song to be redone.

## Requesting a song the room does not have yet (2026-12-25, requested by the owner)
After the request is sent, processing runs all the way to the queue and **waits for nobody on the way**.
- `ImportJob.for_room`: a job submitted with `enqueue_room`. The server fills it in; a value sent by the client is not used.
- **Confirm the title as early as possible**: as soon as the video information has been read, the language model determines the title and artist, at the same time as the download. If the download finishes first, the question is asked before looking for lyrics. The result is in `ImportJob.asks_name: InfoRequest`, and the first entry is the one currently used. Only the person who requested the song and the owner can answer, and it pops up only on the device that sent the request. It does not pop up when many songs are imported at once.
  Answer: `POST /imports/{id}/info { title, artist }`, where the artist can be left empty; `{ dismiss: true }` keeps the current title. If the answer is the same as what is currently used, lyrics are not searched for again. Without an answer the job still finishes as usual, and the field is null after the job ends.
  It follows the setting `import.confirm`: `never` does not ask; `unsure` asks only when the title or artist cannot be read. If the title was already entered when the request was sent, nothing is asked.
- **Missing models do not stop it**: if the installed ones can be used, they are; if not, only the lyrics are done. The job's `notes` contain `without_models`, and the song can be processed again later. Missing download tools still need a decision by the owner. Downloads that are already approved are waited for.
- **If the compute host cannot be reached** for more than 45 seconds, processing moves to another compute host, or to this machine if there is none. If this machine cannot run the models, simple mode is used.
- Lyrics not found: full mode transcribes automatically. Simple mode uses no models, and the song is queued even without lyrics.
- **Order of processing**: songs use the models in the order they were requested, and one song is finished before the next one starts. Songs requested for a room go before songs that are only imported into the library; a song that is already being processed gives way between two steps, not in the middle of one. Downloads and lyrics searches of later songs still run at the same time.
- **The song takes its place in the queue at once** (2026-12-27). `QueueItem.job_id` is the import job while the song is being prepared, and null once it can be sung. `QueueItem.song` is a stand-in until the download is finished: only the title, artist, length and source are known, and `song.id` is the job id. The stand-in shows `ImportRequest.shown_title` and `duration_ms`, which come from the search result and do not affect how the song is recognized.
  - Songs that are not ready are skipped when their turn comes: the next song that can be sung starts, and the skipped one keeps its place. `play_now` on such a song returns `song_not_ready`.
  - Removing it stops the preparation after one minute if nobody else is waiting for the same song; until then it can be undone. When the job fails or is cancelled, its places are removed.
  - `QueueItem.keep`: the one-off song stays in the library after it has been sung. Set it with `ImportRequest.keep` or `update_item {keep}`, by people whom `party.can_import` allows. Others get `forbidden` from `update_item`, and `ImportRequest.keep` is ignored.
- **When a song counts as ready**: full mode waits until the vocals are separated and there are lyrics, or it is certain that none can be made. Simple mode waits until lyrics have been searched for. If this is not finished after 10 minutes, the song is added with the original recording first, and the instrumental replaces it automatically when it is ready.

**“Fix lyrics” for songs in the library** uses the same screen. It always runs on the computer that stores the songs and is not sent to a compute host.
- `GET /songs/{id}/review` is the current data (`edited`, `can_undo`, `job_id`). `POST /songs/{id}/lyrics/search` is the same as `/imports/{id}/search`.
- The content of `POST /songs/{id}/fix` is the same as `/imports/{id}/confirm`. The original lyrics stay in use until it is finished. If the song is being sung, the change waits until it ends, and the job's `notes` contain `after_song`; with `now: true` it is applied as soon as it is ready, also during the song. `hide_lyrics` (`Song.hide_lyrics`) shows or hides the lyrics and takes effect at once without a job.
- `SongReview.lyrics.match_score` and `LyricCandidate.match_score` (0–1) say how much of what is sung is in those lyrics; null when nothing has been transcribed yet.
- People can also change the lyrics of one-off songs they requested themselves, guests included. For songs in the library, guests can only report.
- If manual edits would be lost it returns 409, and runs only when sent again with `discard_edits: true`.
- `POST /songs/{id}/fix/undo { discard_edits? }` goes back to before the last fix, including manual edits. `POST /songs/{id}/report` can also be used by guests, and the song is listed under “To check”.

## Backup and restore (2026-12-24)
Accounts, avatars and banners, scores, favorites, playlists, party rules and settings are saved in one file (`.karabackup`). Songs use `.kara` separately, and recordings are not backed up. Everything is limited to the owner in person; API tokens are not accepted. For the fields see `web/src/lib/api/backup.ts` and `/api/v1/docs`.

- `GET /backup` downloads it. The content is from a single point in time, and others can keep singing while it is made.
- `POST /backup/preview` (the body is the file itself, not multipart) returns a preview, whose id is valid for one hour. `GET /backup/copies` lists the backups kept on this computer, and `GET /backup/preview/{id}` previews one of them. The preview really applies the backup in the database once and rolls it back, so the numbers are the same as for the actual restore.
- `POST /backup/restore { id, mode, settings?, machine_settings?, you?, pin? }` → `{ effect, settings, undo }`. `POST /backup/undo { pin? }` goes back to before the most recent restore, and using it again is a redo. If the current owner has a PIN, it must be included: without it the result is `invalid_input` “pin required”, a wrong one gives `forbidden`, and too many guesses give `rate_limited`.
- Other errors: damaged, incomplete or not one of our files `invalid_input`; newer version `unsupported_format`; `file_too_large`, `disk_full`; preview expired `not_found`; another restore is running `conflict`. No error changes any data.

**PINs are not in the downloaded file.** PINs of only 4 to 6 digits are common, so anyone who gets hold of the hash can try them all offline, and many people use the same one everywhere. Backup files also get passed around. So after restoring to another computer, people who had a PIN are listed in `needs_pin` and have to set a new one themselves; until then they can sign in directly on site. For accounts that are already here, the PIN does not change. Backups kept in `<data folder>/backups` are in the same place as the database with the same protection, so they contain the hashes and the PINs come back with a restore. These files are not offered for download, and if one is uploaded its hashes are not used.
Also not in the file: sign-ins, API tokens, music servers, compute host pairings, `ice_servers` (TURN passwords), the paths of certificates and keys, the path of the cookies file, proxy and mirror URLs that contain a user name and password, guests, and anonymous scores.

**Two kinds of restore**
- `replace`: members, scores, favorites and playlists are replaced with the content of the file. Members who are not in the file are deleted together with their scores and signed out immediately. `merge`: only adds what is missing here and does not change existing content. Duplicate names get a number. Merging the same file twice creates no duplicates.
- The owner cannot be locked out: the owner currently signed in, other owners here and guests are always kept, and the PIN and role here take precedence. When moving to a new computer, the earliest owner in the file is the person currently signed in (`you`, which can be changed or passed as null). Other owners in the file become members first and are listed in `demoted`.
- Settings are in two groups. `settings` (on by default for replace, off by default for merge) covers language, features, party rules, backgrounds, interface and others that also apply on another computer. `machine_settings` (off by default) covers audio devices, the library location, the model tier, proxies and the network. The network is restored only when the host itself does it, and must meet the same PIN rules as the settings page. The library location accepts only a local folder that already exists on this machine. Values this version cannot use are skipped.
- Songs that are not here (`missing_songs`): their scores, favorites and playlist entries are kept for now and are linked when a song with the same id or from the same video is added to the library.

**Backups kept on this computer**: at most one per day, 7 are kept, none is made when the content has not changed, and they are small because they do not contain pitch traces. Before each restore a complete one is saved separately; 3 are kept, for at most 30 days. The recordings it refers to are cleaned up only then. Both are in `<data folder>/backups` and would be lost together if the drive fails, so it is still necessary to download one yourself. None is made when less than 1 GB of space is left.

**File format** (`format` 1): JSON Lines in gzip. The first line is `{product:"keyup", format, app, created_at, private}`, followed in order by `settings`, `song` (only title, artist and source), `account`, `image`, `playlist` and `performance`, and finally `end`, which records the number of entries. A missing entry, a wrong order or anything extra at the end counts as damaged. `format` does not change when fields are only added, and unknown fields are skipped when reading. Limits: file 1 GB, 2 GB unpacked, 8 MB per line, 5,000 accounts, 500,000 scores, 50,000 playlists. Pitch traces are at most 512 MB in total, newest first. Images are encoded again before use.

## Spoken and rapped lines (2026-12-24, requested by the owner)

- `Line.spoken = true` means this line is spoken. During import it is decided from `talk_ms` returned by `melody`: at least 90% of the time with sound in the line is inside `talk_ms`, and the share of steady pitch is below 0.3. Uncertain lines stay treated as singing.
- Speech without matching lyrics produces no notes. When the voice detection model is not installed (for example in light mode), there is no `talk_ms` and all lines are treated as singing.
- For spoken lines the stage draws neither the pitch line nor the singer's voice; it shows only the lyrics and the judgment.
- Scoring ignores pitch: 60% is whether there is sound when there should be speech, and 40% is whether the line starts on time after a pause. The total is combined with the sung lines according to duration.
- “Spoken” can be toggled by hand in the lyric editor. Songs that are already imported are marked automatically only after `melody` is run again.

## Several singers on the stage (2026-12-24, requested by the owner)

- Each microphone has its own pitch detection, line and score. When a microphone is shared, there is only one pitch and one score.
- With two or more singers, if the first singer's theme color is close to white, `#ffae7d` is used instead so that it is not the same color as notes that have not been sung yet. When a song has no parts, the lyrics use the “Everyone” color.
- When two dots overlap, they are shifted left and right, and their height does not change. With three or more singers, or when two sing different notes at the same time, the pitch display is split into several rows.
- A phone can turn on its microphone before the stage is opened, and it connects automatically once the stage opens. This does not work in online rooms, because each person there connects only to their own stage. “Use a phone as a mic” on the ready screen and the idle screen shows the QR of `/r/{code}?mic=1`.

## Relay, recordings and video export (2026-12-25)
**Relay** (`QueueItem.relay`): 2–8 people take turns by line. `plan` has one character per `Chart.lines` entry: `a`–`h` is the singer with that part, `*` is everybody. The server fills it in (`order` = `line`, `section`, `random`); only `custom` uses the plan the client sends. A plan whose length differs from the number of lines counts as no relay.
- Every client and the native engine sing the chart with `Line.part` and `Note.part` replaced by the plan, so a relay behaves like a song that has parts: each person is scored on their own lines and `all` counts for everybody.
- `set_relay` with `null` means singing together, also in a room whose default is `split`. Adding a song with several singers and no `relay` means the same; the room's default applies only to people who are added later.
- Once the song has started the lines cannot be divided again (`conflict`). Another person can still take over a part with `update_item`. If the lyrics are edited meanwhile, the plan of the song being sung stays as it is; waiting songs are divided again at once, the current one when it is sung again.
- The app offers at most 4 people for singing together without a relay. The server does not enforce this.
- One microphone may be used by several singers. Each is scored on their own lines.

**Recording** (`QueueItem.record`, `unrecorded`): a switch per song that everybody can see before and during the song. `unrecorded` lists the current singers who are not recorded, also while the switch is off. `features.recording` still has to be on.
- A relay starts with the switch on and records everybody who has not opted out. Other songs start with it on when at least one singer has `SingerPrefs.save_recordings`.
- In a song that is not a relay, a singer is recorded only if they have `save_recordings`, opted in for this song, or turned the switch on themselves. This also holds for singers who are added later. As soon as somebody has used `set_record`, the switch itself stays as it is when singers change.
- Anybody who may edit the song can take a person out (`set_record {profile_id, on: false}`). Only the person themselves can opt in, or the stage of a local room when they have no device of their own connected. The switch for the whole song follows the same rule: turning it on opts in the people the sender may decide for; the others stay in `unrecorded` until they agree. `record: true` in `enqueue` counts as turning it on, also for whoever requested the song.
- Opting out belongs to the person and the song: it stays when they are replaced and come back, and when the song becomes a relay. It ends when they opt in again, or turn the whole switch on themselves in a song that is not a relay.
- Turning `save_recordings` off opts the person out of the current and all waiting songs, relays included, and drops what was recorded of them in the current one. Turning it on changes nothing that is already in the queue.
- People who are not in the database (visitors with only a name, deleted accounts) are never recorded and cannot be opted in (`forbidden`).
- One file per microphone: mono, without effects and without the music. Second `t` of the file is `t × 1000 × meta.rate` ms of the song. Seeking and repeating overwrite what was there. After a change of speed the voice sung before it is dropped; a change of key is kept in `meta.keys`.
- Recordings made before this have `Performance.voice = null` and already contain the music.
- `Performance.take` is the same for everybody who sang together, and new each time the song is started: singing again from the results is another take. It is the id of the queue item with a suffix; older takes are only the id. Clients should not parse it. Deleting a recording removes only that person's voice, except when a microphone was shared.

**Take API** (the singers, their partners and the owner):
| Endpoint | |
|---|---|
| `PUT /performances/{id}/recording?also=…&meta=<VoiceMeta as JSON>` | without `meta` it counts as already mixed. The performances in `also` must have the same `take` |
| `GET /performances/{id}/take` | `Take` |
| `GET /performances/{id}/voice?fx=<VoiceFx as JSON>&mono=1` | FLAC, 48 kHz, effects applied, starts at song time 0 |
| `GET /performances/{id}/stem/{instrumental\|backing\|lead}` | FLAC, 48 kHz, in the key and at the speed that was sung, with the song's gain |
| `GET /performances/{id}/delay` | `TakeDelay`, after one to two seconds: the `delay_ms` for `TakeVoiceMix` that puts this recording in its place, see below |
| `POST /performances/{id}/mix` (`TakeMix`) | `{download_url}`; M4A (AAC) or FLAC. Without a range it starts at song time 0 and is as long as the song at that speed. `start_ms` and `end_ms` (song time) cut out a part: it sounds exactly like the same part of the whole mix, and second `t` of the file is `start_ms + t × 1000 × rate`. `fade_in_ms` and `fade_out_ms` are lengths in the finished file, for the ends that are really cut. 400 when the range is outside the song or shorter than a second. `conflict` when a recording was deleted or replaced meanwhile |

**Automatic alignment** (`/delay`) has two sources, which `by` names:
- `speaker`: the song that the microphone picked up from the loudspeakers, also far below the voice. It was delayed by the devices alone, so this is the technical delay within a few milliseconds. `sure` is true, and clients may apply it without asking.
- `singing`: the pitch line of the singer against that of the original one, for headphones. It also contains the habit of the singer, and nobody can tell those apart, so it may be off by some tens of milliseconds. `sure` is false; offer it, do not apply it by yourself. Less than 60 ms is not reported, because singers are that early or late by themselves.
- `delay_ms` is null when neither says anything reliable, or when both contradict each other.

**Video** is drawn and encoded in the browser with the stage's own lyric renderer (WebCodecs, H.264, BT.709 in limited range on every device), the sound comes from `/mix`. The file never leaves the device that exports it. A clip is drawn from the same schedule as the whole song, so pictures, sound and running score match that part of it; nothing is scored again. A sound-only export is the file from `/mix`. Exports run one after another in the tab that started them, also while other pages are open, and wait while a song plays on a stage in the same browser.

## Singing the same song together online (0.3, requested by the owner)
`RoomMode::Together` is the default of new online rooms. Everybody sings the whole song at the same time on their own device, singers do not hear each other, and the scores are compared. `turns`, `split` and `chain` stay available as other ways to sing. The mode can only be changed between songs.

**Waiting room** (`phase` = `ready`):
- The singers are everybody who is connected, not a `viewer` and not `watching`, at most `MAX_TOGETHER` (8) people. Somebody with several devices counts once, on the device with the stage. Others watch. The server writes the list into `current.singers` and gives everybody a part, which is only a color here.
- `set_member` carries `ready`, `watching`, `loaded` (0-100) and `key`; fields that are left out do not change. Everybody sets their own. The host can only make somebody watch.
- When everybody is ready and has loaded the song, the server sets `Room.starts_at` 4 seconds ahead (server clock). It is cleared when somebody takes it back, joins or loses the song. `play` of the host starts with those who are ready.
- `Room.round` counts the songs of the evening.

**While singing:**
- `Member.key` is the key of one person: `set_key` changes only the sender, or the stage of the same person when it comes from a phone. `Transport.key` stays 0. The mix, the guide voice and filling in are kept on the device and ignored by the server.
- Only the host (or the owner) can pause, seek, repeat, skip and change the speed. The person who requested the song can skip it in the waiting room.
- `pitch` goes only to those who watch, `live` to everybody. The server replaces the part with the one it gave the sender.
- `watching: true` during the song leaves it. Reloading the page or a lost connection does not: the place is kept and the song goes on.

**Results:** `Room.tonight` (`Standing[]`) adds up the scores of the evening; `was` is the rank before this song. They are shown for at least 20 seconds. `dismiss_result` counts for the sender only; the next waiting room opens when everybody is back or the time is over.

**Voices:** a singer sends their voice to those who watch (at most 6 listeners, about 165 kbit/s each), only while the song plays. Nobody is heard in the waiting room. Somebody who watches chooses whom to hear; the music plays in the key most of them use and the other voices are moved to it.

**Listening to it afterwards:** when the singers used different keys, `/voice?with={performance id}` returns the voice moved to the key of that performance, and `/mix` does the same, so a take always sounds in one key.
