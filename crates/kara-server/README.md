# kara-server

REST, WebSocket, rooms, accounts, scores and static files. The executable is `karaoke-server`; the library's `kara_server::run(ServerConfig) -> ServerHandle` is what the desktop app embeds.

## Demo mode (use this for frontend development)

```powershell
karaoke-server.exe --demo --port 7801 --data .cache/demo-<name>
```

To build it yourself, run `cargo run -p kara-server -- --demo --port 7801 --data .cache/demo-<name>` in the project root.
Debug builds read the web files straight from `web/dist`; only release builds embed them.
Use your own `--port` and `--data` for each developer, so that they do not affect each other.

| Flag | Purpose |
|---|---|
| `--demo` | 12 synthesized songs (six languages, singing together, Zhuyin readings, translations, conflicts), 5 accounts, three months of made-up scores, simulated imports |
| `--demo-setup` | Stops at the first-time setup screen |
| `--demo-native` | Simulates native audio: the server sends pitch, live scores and results itself, so no microphone is needed |
| `--dev-proxy http://localhost:5173` | Web pages go to Vite, the API stays in the server |

- The audio files are synthesized in the background on the first start, within a minute; each finished song sends `song_updated`, and `readiness.playable` becomes true. When ffmpeg is available, background videos are then generated for half of the songs.
- Accounts: 主人 (owner, no PIN), 小夜, 阿哲, Mina, 鎖定測試 (PIN 1234).
- The second song has 3 lyric conflicts. An import URL containing `fail` fails, one containing `confirm` or `unknown` asks for a check, a search for "沒有" returns no results, and a search for `offline` returns an offline error.
- The data is in `<data>/demo` and is rebuilt after you delete it.
- On the Vite side, set `server.proxy = { '/api': { target: 'http://127.0.0.1:7801', ws: true } }`, or go the other way with `--dev-proxy`.

## What a client needs to know

The full API is at `/api/v1/docs` and `/api/v1/openapi.json`. The following are rules that the types do not show.

**Connecting**
- The WebSocket is at `/api/v1/ws`. With `?client=<a random string per tab, 8 characters or more>`, a reconnect keeps the same `member_id`; without it, a client is recognized by account plus device kind.
- Close codes: 4401 the credential is invalid, sign in again; 4400 the Hello was not accepted; 4403 removed from the room; 4410 the room is closed. 4400, 4403 and 4410 send `error` before closing, and the client should not reconnect automatically.
- A null `room` is the local room of this host. A guest coming from the internet must give a room code. `POST /rooms/{code}/code` issues a new room code without affecting the people inside.
- `stage` can be opened only on the host, or by a member or higher.
- Only delivery of the latest room state is guaranteed; pitch and live scores are dropped when the network is congested.
- If saving a score earns badges, the room receives `badge_earned`, one message per badge, before `result`. The score of solo practice (no `room_id`) is sent only to the room that the singer is in.
- The order of `job` and `room_state` is not fixed.

**Queue**
- `room_state` carries the last 30 `history` entries. Removing, clearing and reordering can be undone with `undo_queue`.
- `Room.party` holds the party rules and is broadcast as soon as the settings change.
- Error codes for a failed request to add a song: `queue_duplicate`, `queue_limit`, `queue_full`, `queue_locked`, `song_not_ready`.

**Online rooms**
- `set_member` without `member_id` means yourself. The room host can reorder other people's songs and turn off their microphones, but cannot turn them on for them.
- `remove_member`: the person cannot rejoin for five minutes and is recognized by account and reconnect code. A guest without an account can still get in from another tab.
- `close_room` works only on online rooms. When the number of rooms reaches the limit, `room_limit` is returned.
- The `member_id` of `pitch` and `live` is the sender's; it is null for the host's native audio.
- `ServerInfo.ice_servers` lists only entries that need no password. The full list is in `welcome.ice_servers`, given only to people who have signed in and entered an online room.

**Playback**
- Flow: `idle → ready` (4 seconds, or on `play`) `→ singing → result` (`party.show_result_ms`) `→` next song. `pause` while getting ready cancels the automatic start.
- In the local room, `room.host` is the stage responsible for producing sound. When `host` is not you, only show the picture and do not play sound. When `ServerInfo.native_audio` is true, no web page plays sound.
- The stage sends `position` every second. `playing: false` means it is still loading or buffering: it only corrects the position and does not turn into a pause. When the user presses pause, send `pause`. The stage needs to seek only when its own playback position differs from `transport` by 500 ms or more.
- In online mode, everyone plays on their own, following the server clock. The scores are published when all participants have sent `finished`, or 6 seconds after the first one.
- In `chain` mode, get the delay from `GET /rooms/{code}/chain`: add up each person's `latency_ms` in `order` (120 ms when not reported).
- For scores sent with `finished`, the server fills in the singer, key and personal best and saves them, so there is no need to call `POST /performances`.

**Native audio**
- When `POST /audio/calibrate` measures the current device with a confidence of at least 0.5, the server saves the value to `audio.round_trip_ms` automatically. When the request names a different device, the result is only returned, and the client sends it together with the device in `PATCH /settings`.
- When the speaker disconnects and there is no substitute device, the song pauses and `error` (`audio_device_unavailable`) is sent. After the device returns, press play to continue; sound does not start by itself.
- When an audio file has a problem but can still play, `error` (`unsupported_format`) is sent.

**Microphone effects**
- `set_mic_fx` and `set_mic_gain` can be sent only by the person using that microphone or someone who can manage the room; out-of-range values are clamped. The result is in `mics` of `room_state`. While a slider is being dragged, send at most once every 50 ms.
- When a singer has `singer.fx` set, it is applied to their microphone from getting ready until the song ends, then restored. Their own adjustments during this time are saved to `singer.fx`; other people's adjustments last only until this song ends.
- With a phone as a microphone, `mics` gains a `phone-<member_id>` entry, its state is in `phone_mics`, and it is not written to the settings. The `speaker` of `set_phone_mic` (off by default) is switched by the person or someone who can manage the room; `muted` can be changed only by the latter. Without native audio, switching the speaker gets `feature_disabled`.
- In other cases, an adjustment is the setting of the microphone itself and is written to the settings file within a few seconds. Online rooms have no shared microphones, so each browser applies `singer.fx` itself.

- Volume and device status are at `GET /audio/status`; `levels` is the live volume of each microphone.

**Accounts**
- `ProfileStats.xp` is the amount collected within the current level and `xp_next_level` is the amount this level needs; dividing them gives the progress.
- When a guest calls `POST /profiles` with their own credential, they become a member in place and keep their scores.
- Unscored singing leaves no record and earns no experience points. The exception is people who consented to recording: they get a record with a null `score`, so that the recording has something to attach to.
- For who gets recorded, see "Recording consent and deletion, feature switches" in `docs/CONTRACTS.md`; the rules are in `src/recording.rs`. Bleed between microphones cannot be separated: when people stand close together, other voices can still reach the microphone of a person who consented.
- `GET /songs/{id}/leaderboard?since=<milliseconds>` counts only scores after that time.
- `score.trace` is empty in the list of performance records; only the query for a single record has it.
- An owner without a PIN can sign in only on the host.
- For origins, room codes, approval, PINs, playback permissions and the various count limits, see "Origins, accounts and permissions" in `docs/CONTRACTS.md`.

**Importing**
- Only the owner can import from sites other than YouTube and Bilibili, or from file paths on the host. When `party.can_import` does not allow it, importing, uploading and resolving a URL all get `forbidden`. The count limits apply only to guests.
- `POST /import/resolve?detail=true` expands a playlist; `POST /imports/batch` submits several songs at once, and an item that cannot be imported becomes a failed job.
- `mode: "simple"` has only the music, video and lyrics, runs no models and is not scored. `temporary: true` is a one-time song, deleted after 24 hours with no record left.
- A new song has to be checked by the person who imported it or by the owner before it joins the library (`import.confirm`: `always`, `unsure`, `never`). The content is in `ImportJob.review`, and processing does not stop to wait.
  `POST /imports/{id}/confirm`, `POST /imports/confirm` (several songs), `POST /imports/{id}/search` (search for lyrics by hand). A guest receives only their own `review`.
- When the lyrics of a song in the library are wrong: `GET /songs/{id}/review`, `POST /songs/{id}/lyrics/search`, `/fix`, `/fix/undo`. The content is the same as for import confirmation, and they are limited to members and the owner.
  The old lyrics are sung until the new ones are finished, and if someone is singing the song, the swap waits until they are done. Guests can only report it with `/report`, and the song is then listed under "To check".
  Fixes are always processed on the computer that stores the song and are not handed to a compute host.
  Unchecked songs are not in `/songs`, but can still be read by ID and added to the queue. `DELETE /imports/{id}` also deletes the unchecked song; it returns `conflict` when the song is in the queue or playing.
- A song processed by a compute host is checked on this computer at the venue: the compute host only receives the content, `compute/remote.rs` keeps the answer and sends it later if the connection is down.
- When `needs_info` has a value, the song name can be supplied with `POST /imports/{id}/info`; the job does not stop to wait.
- Large files and `.kara` files are uploaded in chunks with `/uploads/resumable`, continuing after a disconnect from the position that the server reports.
- `POST /imports/{id}/retry` accepts `mode` or `local: true` (process it on this computer instead).

**Editing**: the `ETag` of `GET /songs/{id}/chart` is the version. When `PUT` carries `If-Match` and someone else has made a change, it returns 409 `conflict` without overwriting; without it, the chart is simply saved. Resolving a conflict (`POST …/conflicts/{cid}`, whose response carries a new `ETag`) and replacing the lyrics (`POST …/lyrics/apply`) work the same way; if someone saves while a lyric replacement job is running, the job fails with `conflict` and keeps their content. For lines that have no timing yet, set both start and end to 0. The chart's `offset_ms` is stored and returned as is, and the client adds it to the times itself.

**Files**: a song file URL is cached permanently only with `?v=<any version>` added; `Asset.bytes` is a good choice.

## Maintenance (Settings page)

- `GET /tools?check=true` checks for new versions and `POST /tools/{id}/update` updates in the background, with progress in `updating`; `rollback` switches back to the previous version.
- `GET /storage` gives the size of each kind of file, `POST /library/rescan` reads the library again, `GET /models/tiers` gives the models used by each tier, and `DELETE /models/{id}/download` stops a download.
- API tokens (`/tokens`) work only when `features.public_api` is on, and are shown once, when created. `read` can only read and watch; `control` is equivalent to a member. A token created by the owner has no owner permissions either, and cannot manage accounts or tokens.
- Backup and restore (`/backup`): for the format, the trade-off about PINs and the two ways to restore, see "Backup and restore" in docs/CONTRACTS.md. `backup.rs` handles the files and applying them, `api/backup.rs` handles uploading, confirmation and settings. The daily backup is checked every hour by `maintenance` in `lib.rs`. When the database gains account-related columns or tables, add them to `backup.rs` too.

## Compute host

A computer without a graphics card can hand song processing to another one. On the compute host, turn on `PATCH /compute/share {"enabled": true}` and get a pairing code with `POST /compute/share/code`; the computer at the venue pairs with `POST /compute/host {url, code}`.

- Singing, the queue and the phone remote all stay on the computer at the venue. The compute host only runs the models and sends each finished song back.
- When it cannot be reached, a job stays in `waiting_for_host` and retries automatically; `retry` can also switch it to simple mode or process it on this computer. Uploads and downloads can both resume, and continue after a restart.
- Before going out, use `POST /compute/host/sync {playlist_ids}` to fetch whole playlists to the computer at the venue.
- A private network such as Tailscale with an http URL is recommended: the self-signed certificate of the compute host cannot be verified by the other computer.
- Reprocessing and applying lyrics are not sent to the compute host and run only locally.
- The credential does not appear in settings responses; changing the URL requires pairing again.

## Installation and outside access

- First-time setup can be done only on the host, or with the setup code printed on the console when `--headless` is given.
- Forgot the owner's PIN: run `karaoke-server --reset-owner-pin` on the host.
- Each installation generates its own self-signed certificate authority, restricted to signing local network addresses. The installation steps are at `GET /api/v1/tls`.
- When exposing the server through a reverse proxy, set `network.public_url`. With a raw TCP tunnel, always add `--untrusted-loopback`, or outside connections are treated as the person at the host.
- A reverse proxy that is not on the same machine must be listed with `--trusted-proxy <address>`, or everyone coming through it is treated as external. Mark addresses shared by many people (the Docker gateway, a raw TCP tunnel on another computer) with `--shared-address`; they are always treated as external.
- Rotating backgrounds are in `<folder>/backgrounds/`, listed in `list.json`. Videos are converted to H.264 MP4 with FFmpeg; without FFmpeg, only the headers of MP4 and WebM files are read and the files are used as is, and the stage skips any that cannot play.
- Only a Host of localhost, a local network address, `karaoke.local`, the machine name or that of `public_url` is accepted; allow other names with `--allow-host`.

## Layout

`api/` routes, `rooms/state.rs` room rules (no I/O), `rooms/outbox.rs` the send queue, `services.rs` the boundary with other modules, `adapters/` the actual wiring, `compute/` the compute host (`share` is the side that provides compute, `remote` and `sync` the side that uses it), `demo/` demo data, `security.rs` origin checks and identity, `net.rs` listening ports and mDNS.

## Tests

```powershell
cargo test -p kara-server
```

## Known limitations

- The Vite hot reload WebSocket does not go through `--dev-proxy`; the browser connects to Vite directly.
