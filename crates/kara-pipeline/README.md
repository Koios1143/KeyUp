# kara-pipeline

The import flow and the song library.

## Interface

- `Stack::open(data_dir, models_dir, &settings)`: wires up tools, media, models, lyrics and the flow; this is all the server needs.
- `Pipeline`: `submit`, `reprocess`, `apply_lyrics`, `cancel`, `retry`, `retry_as`, `set_info`, `dismiss_info`, `answer_models`,
  `keep_song`, `remove_temporary`, `delete_song`, `save_chart`, `set_offset`, `resolve_conflict`, `subscribe` (`PipelineEvent`), `shutdown`.
- `AppSettings.library_path` sets the location of the library; when empty, `<data>/library` is used.
- `Library`: reading and writing song packages, scanning, checking, repairing, importing folders, size statistics. `song.json` is the single source of truth and is read again before every change.

Flow: Fetch → (Separate ∥ Lyrics) → Transcribe → Verify → Align → Melody → Package.

- After Fetch, the original audio can be played; after Separate, the song can be sung and `SongReady` is sent once; each later stage updates the song.
- A failed stage does not affect the other stages: the job is still `Done`, `error` is the first error, and `retry` redoes only the failed stages and the ones that depend on them.
  Only a failed download or a full disk makes a job `Failed`.
- Jobs are stored in `<data>/jobs/*.json` and continue from the unfinished stages after a restart. Intermediate results are in `work/` of the song package.
  When the program exits abnormally twice in a row while running the same stage, the job is marked as failed and must be retried by hand. A normal shutdown does not count.
- Lyrics: after comparison with the recognition result, they are adopted, patched or replaced by the recognition result; lyrics provided or chosen by the user are not overruled.
  When the recognition quality is only `Basic`, lyrics of matching length are not discarded just for a low score, only marked as needing a check.
- While models or the Python environment are downloading, the state is `DownloadingModel`, and the stage's `progress` is the download progress, which does not count toward the overall progress.
- `sections` and `preview_ms` follow the audio and do not include `Chart.offset_ms`; `offset_ms` is kept when the lyrics are replaced.
- The chorus is judged from repetition in the melody and backing vocals, repetition in the lyrics, volume and pitch together (`sections.rs`); a repeated quiet opening does not count.
  When the evidence is insufficient, there is no `chorus` in `sections`, and `preview_ms` is still the best guess, starting before the beginning of a line.
  Recompute older songs with `reprocess(id, [Package])`, which needs no models; `--example sections` only lists the old and new results and changes no files.
- `ImportJob.eta_ms` is estimated from how long each stage took in the past (`<data>/stage_times.json`) and does not include waiting for the GPU.

### Queue

- Jobs run in the order they were submitted, downloading two songs at a time; separation takes priority over other model stages. A failed song does not affect the ones after it.
- Without a network or when rate limited, retries are automatic, with the interval growing from 10 seconds to 1 hour, at most 8 times (2 for lyrics, 3 for one-time songs).
  A job holds no slot while waiting; while waiting for a download the state is `Queued` and `error` is the reason. `retry` tries again immediately.
- `retry_as(id, mode)` switches to another mode, also for finished jobs. `playlists(id)` is the playlists to add the song to, and `SongReady` carries them too.

### Simple mode and one-time songs

- `ImportMode::Simple` has only Fetch → Lyrics → Package, uses no models and does not wait behind full imports.
- The source's timing is used only when it has timing and the length differs by no more than 2 seconds; otherwise only the text is shown. `reprocess` with any model stage upgrades it to a full song.
- `temporary` songs are not in `Library::list()`; list them with `temporary()`. The server calls `remove_temporary(songs in the queue, age limit)` periodically.

### Files without names

- The name is taken from the user, tags, video title and file name, in that order. File names such as `audio` or `track 01` are not used for searching.
- After recognition, a few short lines are used to search in reverse. The title is filled in automatically only when a check of the whole song passes; the artist is filled in only when there is no other version of the same length.
- A new song has to be checked before it joins the library (`review.rs`; for the rules see "Confirming imports" in docs/CONTRACTS.md). `ImportJob.review` appears after the lyrics are selected and is updated after listening;
  `Pipeline::confirm` can be answered at any time and reruns only the affected steps, not separation. A confirmed name is recorded as `by_user` in `source.json`, and no step may change it.
  The questions are stored in `review.json` in the job folder, and manual search results in `found.json`; `Library::list` does not include unconfirmed songs, only `Library::unconfirmed` does.
- Fixing the lyrics of a song in the library afterwards (`fix.rs`) shares `Pipeline::weigh` with confirmation. The new lyrics are made in a copy at `<library>/.drafts/<id>` (without media files, named `<id>~fix`),
  and are swapped in only when everything succeeds and no one is singing the song (`Pipeline::watch_songs`). The content from before the swap is in `work/former` and can be restored only once.
  `work/edited.json` records whether someone has edited the lyrics by hand; if so, `discard_edits` is needed to replace them. If someone changes the lyrics while the new ones are being made, that person's version wins and the job fails.
- Download site names, `Track 01`, `Unknown Artist` and the like in file names and tags do not count as song information (`names.rs`); when the title is unknown, the confirmation screen leaves it blank and includes `file_name`.
  When processing for another computer, use `submit_for_client`: nothing is asked here, and the content is obtained with `Pipeline::review`. The first few lines of lyrics must not be written to log files.
- When unsure, `ImportJob.needs_info` is set and the job completes as usual. `set_info(job or song, …)` reruns only lyrics, verification, alignment and packaging;
  if the song is still being processed, the same job does this at the end.

### Reading titles

- When the site or tags do not clearly state the title and artist, `read_title` reads them once after Fetch (at the same time as separation), and only its title, artist and wording are used for searching. If nothing usable is found, the cleaned-up original title is searched as well.
- In full mode, the recording decides: a name is written only if the adopted lyrics carry it and the text around the title says so too; when unsure, `needs_info` is set.
- Simple mode has no recording to check against, so a result is adopted directly only when the title, artist and length (within 2 seconds) all match; otherwise the options are listed.
- An artist read this way is used only for searching and suggestions and is not written into the song. It is stored only when a lyrics source states both this title and this artist, or the user chooses it; otherwise the artist is left empty and the options are listed.
  When the text also says that someone else sang the song (for example the name of a work next to an artist), the choice is left to the user as well. The name verified against the recording comes first among the suggestions.
- When there is no model, or it is turned off, times out or fails, rules are used instead and the import is not affected; a timeout or failure is recorded in `ImportJob.notes` (`TitleByRules`). When only the uploader name could serve as the artist, it is not listed as a suggestion.
- As soon as a job is added, the engine is asked to load the model (`expect_title`); downloading the audio usually takes long enough for it to be ready. It is released once the title has been read.

### Language

Checked in this order: what the user specified, lyrics whose title, artist and length all match, the text of the title, the detection model. If the earlier ones agree, the model is not run; it runs only when they disagree.

- With only Han characters, Mandarin, Cantonese and Taiwanese cannot be told apart, unless the title, artist or tags contain words such as 「粵語」 or 「台語」.
- When the speech recognition model stands in for the detection model, the result is marked as unsure, and it does not overrule lyrics that contain kana or hangul.
- A result outside the configured singing languages (`ModelSettings.languages`) needs a higher confidence to be accepted. When only one language is selected and there are no other clues, that one is used and marked as unsure.
- `Library::language(song)` returns the language, what decided it, whether it is certain, and the result of each source of evidence (stored in `work/evidence.json`).
- Passing a different language to `set_info` runs recognition again; from then on the user's choice stands.

### Version check

`save_chart_if`, `resolve_conflict_if` and `apply_lyrics_if` take the version from `Library::chart_revision` and return `conflict` if the chart has been changed.
A lyric application job also checks before every write, so edits made while it runs are not overwritten.

When the video title has no artist, it is taken from lyrics that passed verification and match in length; if the sources disagree, they are listed as suggestions.

### Word timing

When the source has manual word timing that agrees overall with the alignment model, the source times plus the measured offset are used; lines that disagree use the model's times.
The result is recorded in `work/timing.json` and is not written into `Chart.offset_ms`.
The source, `external_id`, length and score of the adopted lyrics are recorded in `work/evidence.json`. When the text scores are tied, the closest length is chosen.

### Missing models

Nothing is downloaded automatically. Before a stage starts, the engine is asked what is missing (`MlEngine::needs`). When something is missing:

- The state is `WaitingForModels`, and `ImportJob.needs_models` lists every item and size that this song will use from here on. It holds no slot, other songs proceed as usual, and the question is still there after a restart.
- `answer_models(job, answer, whether to apply to all waiting jobs)`: `Download` downloads only the listed items; `UseInstalled` switches to the installed models;
  `LyricsOnly` skips recognition and uses only the lyrics that were found. The last two apply only to this song, and `can_use_installed` and `can_skip` say whether they can be chosen.
- Items allowed on the Settings page (`ModelStore::permit`) are downloaded directly without asking. When they are installed from somewhere else, the job continues by itself.
- When the song's language is not one of the configured singing languages and the model for that language is missing, `needs_models.lang` is that language. Earlier answers do not count, and the question is asked again.
- The same applies to yt-dlp, Deno and FFmpeg, which are needed to fetch URLs, except that downloading is the only choice.

### .kara song files (`archive`)

- `Pipeline::export` returns an `Export`: `save` writes a file, and `stream(start, end)` serves downloads and resuming without a temporary file.
- `inspect_archive` reads only the directory; a song that cannot be imported has `too_new` or `damaged` as its `problem`.
- `import_archive` and `import_archive_file` first check the paths, sizes, SHA-256 and media content in a temporary folder of the library, then move everything in at once.
- Private data such as the original file path, who added the song and play history is not included.
- Limits: `song.json` 1 MB, chart and pitch 8 MB each, lyrics source 4 MB, songs 30 minutes. Only one file is read at a time; a view that waits more than 20 seconds returns `RateLimited`, and waiting does not occupy a thread.
- Before the directory is read, the end record of the file (including the 64-bit version) is checked: at most 32,001 entries and a directory of at most 8 MB. The record must be at the very end of the file, with no comment, and the directory must come immediately before it.

## Tests

    cargo test -p kara-pipeline
    cargo run -p kara-pipeline --example import -- <file or URL> [--tier light] [--no-search] [--simple] [--export song.kara]

    # Accuracy of title and artist over 80 titles; --rules runs the rules only, --cpu uses no GPU
    cargo run -p kara-pipeline --example titles -- [--rules | --cpu]
    # `examples/recorded.json` holds the search results for the 80 cases (names and lengths only); tests use it to confirm that no wrong artist is stored
    # Also search the lyrics sources for real and measure the share of names found, ranked first and final; results are kept in the folder, one search every 6 seconds, stopping when rate limited
    cargo run -p kara-pipeline --example titles -- --search <folder>

Unit tests use the fake media, lyrics and models in `testing.rs`.

## Known limitations

- A song can have only one job at a time.
- A change to `parallel_jobs` takes effect only after a restart.
- Only the lyrics and timing are taken from UltraStar files; the notes are still produced by the model.
- Content longer than 30 minutes is rejected.
