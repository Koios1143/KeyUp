# kara-media

Finds, downloads and decodes songs. Tools (yt-dlp, ffmpeg and others) always run as separate processes and are never linked.

## Usage
```rust
let tools = Tools::new(data.join("tools"), ToolsOptions::default())?;
let cache = MediaCache::open(data.join("cache"))?;
let sources = Sources::new(tools.clone(), cache, SourceConfig::from(&settings.import))?;

let found = sources.search("歌名", None, 20).await;              // hits and per-platform errors
let m = sources.for_url(url)?.fetch(url, &FetchOptions::default(), &|p| {}).await?;
let local = sources.local().fetch(path, &opts, &|p| {}).await?;  // local files need an explicit call

let ff = tools.ffmpeg().await?;
let v = remux_video(&ff, video, &out_mp4, 1080, &progress, &cancel).await?;
decode_to_flac(&ff, &m.audio, &out_flac, Some(v.zero_s), &progress, &cancel).await?;  // pass None when there is no video
```
Process the video before decoding the audio: `zero_s` aligns the two at second 0.

### Adding several at once: `resolve(text)`
```rust
let r = sources.resolve(text, &ResolveOptions::default(), &|e| match e {
    ResolveEvent::Started { links } => {}          // how many links were found
    ResolveEvent::Hit { link, hit } => {}          // each song is sent as soon as it is read
    ResolveEvent::LinkDone { link, report } => {}  // the link's name, count and errors
}).await?;                                         // r.hits is deduplicated, in pasted order
```
- Finds links in any text: commas, line breaks, full-width punctuation, adjacent Chinese text, links run together, share messages and bare BV ids all work; b23.tv and youtu.be are expanded.
- Expands YouTube playlists, Bilibili collections, series, public favorites folders and multi-part videos. The first 200 entries of each list are read, with at most 100 links and 1000 songs per call; beyond that, `truncated = true`.
- Dead, private and live entries are skipped and counted in `unavailable`; they still take up places among the 200.
- **A link that points to a single video adds only that video.** If it came from a playlist or collection, `report.part_of` carries the list; the UI can ask "Add the whole list?" and pass `part_of.url` back to `resolve`.
- Links shared from the Bilibili app always carry `p=1`, so that counts as the whole video; only `p=2` and higher mean a single part.
- A YouTube Mix is not expanded: a video link with a Mix adds only the video, and a pure Mix link returns `UnsupportedFormat`.
- A single link's error goes into that link's `report.error` and does not affect other links.

| Module | Contents |
|---|---|
| `tools` | Locate, install, pin, update, roll back and check. One folder per version, with `manifest.json` pointing to the current one; downloads are always checked against SHA-256, and a switch happens only after a successful trial run |
| `sources` | `MediaSource`: YouTube, Bilibili, other sites and local files (tags, cover, lyrics file with the same name) |
| `sources::servers` | Jellyfin, Subsonic (Navidrome and others) and Plex: `Connector` signs in and checks, `MusicServers` searches the connected ones and fetches covers, and `library://` addresses are a `MediaSource` like any other. The sign-ins are in the file `SourceConfig::servers_file` |
| `decode` | 48 kHz FLAC, faststart MP4, EBU R128, waveform; `background_video` turns any video (iPhone `.mov`, HEVC, HDR) into a silent H.264 MP4 with a short side of at most 1080 |
| `picture` | Cover JPEG and dominant color (`None` for grayscale images) |
| `title` | Guesses song title, artist and version from a video title, with a confidence value |
| `cache` | `<data>/cache/media/<platform>/<id>`; the same video is downloaded only once |

Errors are all `MediaError { code: ErrorCode, message }` and convert to `ApiError`. Cancel with a `CancellationToken` or just drop the future; both end the whole process tree.

## Security
- URLs go after `--` and never through a shell; the user's own yt-dlp configuration and plugins are ignored; cookie files are used as copies.
- Generic URLs reject private network addresses. yt-dlp connects through a local proxy (`guard.rs`), and redirects and follow-up requests are checked one by one too.
  A `http://` proxy set by the user is chained behind it; that proxy resolves the names, so the addresses it resolves cannot be checked; with other kinds of proxy, generic URLs cannot be fetched.
- Music servers do not go through the guard, because they are usually in the private network. Instead their client only talks to exactly the scheme, host and port the owner entered. A redirect elsewhere fails, so the sign-in never leaves that server. Answers are limited in size and time (JSON 8 MB and 20 s, covers 12 MB, files 2 GiB and one hour), and what they say is cleaned like any other text from outside. Paths given by a server are only used when they stay on that server.
  `Credential` prints nothing in `Debug`, and errors carry neither addresses nor tokens.
- ffmpeg can only open local files, with restricted container formats (playlist files are rejected). A file with no declared length is decoded for at most 30 minutes and 1 second and rejected if longer.
  ffmpeg fills timestamp gaps with silence in memory, so everything beyond the limit is dropped and the audio converted to 48 kHz stereo before the gaps are filled.
- Images and video are limited to 8K (36 million pixels), audio to 3 MHz and 64 channels. ffmpeg and ffprobe also have memory limits (5 GB for video conversion, 1.5 GB for everything else), enforced by a job object on Windows or `RLIMIT_DATA` on Linux; macOS has no such layer.

## Tests
```
cargo test -p kara-media                                   # needs ffmpeg on PATH
KARAOKE_DATA=… cargo test -p kara-media --test media -- --ignored --nocapture live_youtube
```
`tests/servers.rs` runs all three kinds of music server against small fake ones. Its `live_*` tests use the public demo servers of Navidrome and Jellyfin and each fetch one song.
`examples/fake-ytdlp.rs` is a fake yt-dlp for testing. `live_resolve` also needs `KARA_LIVE_TEXT` (reads information only). `live_full_import` also needs `KARA_LIVE_URL`; use only CC or public domain videos.

## Known limits
- Searching, reading links and decoding never install tools. When one is missing they return `ToolsMissing`, with `items` listing everything online import needs; the import job installs them only after consent.
  A system yt-dlp that is too old also counts as missing. The version installed by this program keeps updating automatically.
- ffmpeg auto-install: Windows and Linux use BtbN's LGPL build; no official LGPL build was found for macOS, so the martin-riedl.de build is used (run as a separate process).
- Deno has no musl build, so Alpine needs its own Node 22 or later.
- Plex has no public demo server, so it is only tested against the fake one. Its lyrics are not in the documented API and are not read; lyrics inside the file are.
- Music servers with a certificate the system does not trust cannot be connected.
- Subtitle tracks embedded in video files and YouTube subtitles are not supported yet.
- `resolve` does not support channel or uploader home pages, whole anime seasons (`ss`) or audio favorites; a multi-part video inside a collection counts only its first part.
- A YouTube playlist read and sent on the fly gives no total, so `total` is `None`.
- YouTube may ask to "confirm you're not a bot", which returns `SourceNeedsLogin`; this crate does not bypass it, and the user supplies cookies.
- Bilibili answers 412 to requests that pretend to be Chrome, so the connection identifies itself as `karaoke/0.1`.
- The title rules cannot split "artist title" with no separator; they return low confidence with both orders.
