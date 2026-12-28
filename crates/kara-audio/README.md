# kara-audio

Native stage audio engine: synchronized stem playback, key and speed change, multiple microphones, monitoring effects, pitch and scoring, latency calibration and recording. Used by console and desktop mode.

## Interface

- `Engine::new(&AudioSettings)` opens the devices and threads. It starts even when a device is missing: `status().missing` lists it, and it is reconnected when plugged in.
- `StageAudio` trait: `load`, `unload`, `play`, `pause`, `seek`, `set_transport`, `set_mics`, `set_mic_fx`, `set_mic_gain`, `set_singers`, `finish`, `position_ms`, `events`. All take `&self` and can be called from any thread.
- `Engine` also has `configure`, `status`, `mic_levels`, `set_scoring`, `calibrate`, `start_recording` / `stop_recording`.
- `list_devices()`; `calibrate(&settings, mic_id, level_db)` is for cases without a resident engine.
- `OfflineEngine`: the same code without opening any device, computed block by block. For tests.
- `take`: turns recordings into files that can be listened to, see below.
- `SongPaths`: `from_song` (a song in the database) or `from_dir` (`instrumental/lead/backing/vocals/male/female/original.*`). Without stems, `original` is played.

`set_transport` only seeks when the position differs from the previous prediction by more than 120 ms, so server broadcasts can be forwarded as they are. Use `seek` for an exact jump.

`set_singers` gives each microphone one or more parts. When several people share one, each part is scored separately and counts only its own lines, and `Ended` has a result for each. The `part` of a `Pitch` event is whoever has the turn at that moment; time between two lines goes to the nearer line. When the list changes, the parts that stay keep their scores.

## External microphones (phones)

`add_external_mic(id, label, part)` returns an `ExternalMic`. Send audio with `push(samples, sample_rate, Capture { index, at_ns })`; dropping it removes it. From there on it takes the same path as a microphone plugged into the host: effects, level, scoring, recording.

- `index` is the number of the first sample, used to detect loss and reordering; `at_ns` is the capture time (`clock_ns()`). Without `at_ns` the fastest packet is taken as zero delay, and scoring is late by that much.
- The waiting time adapts to how irregularly packets arrive, up to 150 ms. To lengthen or shorten it, one pitch period at a time is spliced in or out, which does not change the pitch. Clock drift is compensated by fine-tuning the sample rate within ±0.3 %.
- Audio that did not arrive is continued from the previous period and fades out within 60 ms.
- Latency is computed per microphone, and scoring and recording are aligned to each one's own. `status().external` has latency, jitter, clock drift and the length of audio filled in.
- Joining and leaving do not affect other microphones. The same id coming back after leaving continues its score; one that does not come back but sang for more than five seconds is still listed in the results.
- Not played through the speakers by default. `set_mic_speaker(id, Some(SPEAKER_DB))` turns it on; it stays silent with `MonitorMode::Off`. Feedback protection applies to speaker playback; it leaves room for some more volume, but does not guarantee freedom from howling at any volume.

Results with a simulated network (from capture to the mixer, 8 ms packets, 10 ms callback, including 4 ms network latency): 24 ms without jitter, 34 ms with typical Wi-Fi jitter; with 5 % loss the weakest 8 ms still has 66 % of the level; after a 300 ms dropout the original latency is back within 2 seconds; with 150–200 ppm clock drift over ten minutes, latency varies by less than 1 ms.

## Recording

After `start_recording`, each microphone writes its own `{name}-1.flac`, `{name}-2.flac` and so on: mono, 48 kHz, 16-bit, without backing track or effects, with the microphone level applied. `stop_recording` returns the files, the speed and the key of each section.

- Second t of a file is millisecond `t × 1000 × rate` of the song, based on the position the singer was hearing. Each microphone's own latency is subtracted; in the simulated environment it is within 1.2 ms of the song.
- Jumping, singing a section again and looping overwrite the same position, pausing leaves nothing behind, and places that were not sung are silent.
- Changing the speed midway, or loading another song, starts the recording over. Key changes are noted in `keys`; for a section sung again, the last time counts.
- A microphone that joins midway gets a file too. Those not listed in `set_recorded_mics` are not recorded; when one is removed midway, what was recorded of it is discarded.
- `heard_ms` is the time the level was above −45 dBFS, used to tell whether anyone sang.
- During recording the folder holds `.pcm.part` temporary files, about 6 MB per microphone per minute, deleted at the end. They remain if the program exits abnormally.

## Output (`take`)

Opens no device and writes while reading, so a whole song is never held in memory. All output is 48 kHz, 16-bit FLAC starting at the beginning of the song, and appears under its final name only when complete. `progress` returning false cancels.

- `stem`: one stem, with the key and speed used while singing and that file's level correction. When key and speed are the original ones, the content is unchanged.
- `voice`: one recording with effects; the ending includes the reverb and echo.
- `mix`: stems and voices combined into one file. Each voice has its own effects, level, time adjustment and audible ranges; ranges are applied before the effects, so echoes end naturally. The `fill` ranges add the original vocals at gain 1. A limiter comes last, so there is no clipping.
- `level_db`, `song_level_db`, `suggest_gain_db`: compare the voice with the backing track by BS.1770 loudness (LUFS) and suggest making the voice 1.5 dB louder than the backing track, limited to −12 to +18 dB. The voice is measured before effects.

For a four-minute song with two voices and three stems, mixing takes about 3 seconds, or about 6 seconds with key or speed change (release, synthesized audio).

## Vocal effects

- The effects are in `kara_dsp::voice`, one set per microphone. `set_mic_fx` and `set_mic_gain` take effect immediately; `set_mics` and `configure` reopen devices only when a device, channel or the microphone list changes.
- Scoring, pitch and recording always use the dry voice.
- `MonitorMode::Hardware`: singers hear themselves directly through the interface, so only echo, reverb and harmony are output. Tune and voice change cannot be heard, `status().voice_change_audible` is false, and the UI should say so.
- `MonitorMode::Software`: everything is available. With tune or voice change on, monitoring is another 20 ms later (`voice_change_latency_ms`).
- Feedback protection (`voice::FeedbackGuard`) is at the very front of the effect chain, adds no latency and does not affect scoring. When `AudioSettings.feedback_guard` is `None` it is automatic: on for voices played through loudspeakers; off when the output is headphones, or for local microphones with `Hardware` monitoring. Headphones are recognized by the type the system reports or by the device name; what is connected behind an external mixer cannot be known. `AudioEvent::Feedback` is sent once when it starts and once when it ends.
- Recordings have no effects; tune and voice change are applied only at output.
- Tune, harmony and tempo-synced echo use the `musical_key` and `bpm` of `SongPaths` (filled in by `from_song`) and the chart.

To listen to the presets: `cargo run -p kara-audio --example fx_demo -- <output folder>`

## Architecture

Internally fixed at 48 kHz, computed every 64 frames. Decoding → memory → deck thread (looping, key and speed change, prepares about 85 ms ahead) → playback callback (mixing, microphones, vocal effects, limiting) → analysis thread (bleed, pitch, scoring, fill-in, recording). The callbacks have no locks, allocations or I/O. Level, pause and seek take effect immediately; key and speed changes are heard after about 85 ms.

- `position_ms()` is the position audible right now. Pitch times already have the playback, capture and bleed cancellation latency subtracted.
- Windows first tries `IAudioClient3` (the shortest period the driver offers) or exclusive mode, and falls back to cpal shared mode on failure. Other platforms use cpal.
- Each microphone's sample rate is continuously fine-tuned from timestamps, compensating the clock drift between the capture and playback devices.
- Key and speed change use the bundled signalsmith-stretch (MIT, `native/`). Its phase interpolation and harmonic spacing estimate have been changed: the original was off by 10–30 cents on low notes, and vocal formants moved with the pitch. Every change has a `Modified/Added for kara-audio` comment.

## Tests

```
cargo test -p kara-audio --lib          # opens no audio device
cargo test -p kara-audio --lib -- --ignored --nocapture pitch_error   # key change error per pitch
cargo test --release -p kara-audio --lib -- --ignored --nocapture how_fast   # how long writing output files takes
cargo run --release -p kara-audio --example devices -- --probe        # open the default devices for one second and print the latency
cargo run --release -p kara-audio --example play -- <folder> --key 2 --default-mic
```

## Scoring through an amplifier (`tests/wirings.rs`)

`cargo test -p kara-audio --test wirings` checks four wirings with synthesized singing and confirms that the microphone does not affect the output. The table below shows average total scores from `-- --ignored recorded_singers`: 12 real a cappella clips from Vocadito, plus a simulated room (RT60 0.35 s) and 120 ms of TV delay. These are not recordings from real equipment.

| Wiring | Situation | Average |
|---|---|---|
| Control | One microphone, no other sound / singing a different song | 96.0 / 4.4 |
| One input each | Two singing in unison, the first singer | 88.5 |
| One input each | The other sings something else: first singer / the other | 84.7 / 6.6 |
| Mixed into one input | One person, light echo / strong echo | 85.7 / 73.0 |
| Mixed into one input | One person, strong echo, music equally loud / 6 dB louder | 70.7 / 64.3 |
| Mixed into one input | Nobody singing / singing a different song | 1.5 / 4.8 |
| Mixed into one input | Two people on one score: unison / an octave apart / harmony in thirds | 89.9 / 67.8 / 19.9 |
| Room pickup | Voice relative to music +6 / 0 / −6 dB | 77.5 / 74.7 / 67.9 |
| Room pickup | +3 dB with guide vocals on | 64.6 |
| Room pickup | Nobody singing / singing a different song | 0.2–2.0 / about 4 |

Individual songs differ widely: up to 55 points lower with room pickup, and up to 79 points lower with guide vocals on.

## Known limitations

- Opus / WebM cannot be read; convert to FLAC on import.
- Software monitoring mode has one round trip of latency.
- The time of a key change is recorded up to about 60 ms earlier than it is actually heard.
- When a phone's waiting time changes, bleed cancellation needs a moment to adapt again.
- External microphones cannot be measured with `calibrate`; capture latency that the phone system does not report is not counted.
- ASIO requires obtaining the Steinberg SDK yourself and building with `--features asio`; untested.
- When a microphone is set to the system default, changing the system default while running does not switch it; the playback device does switch.
- The playing song is held in memory as 16-bit, about 140 MB for three stems of four minutes.
- Without calibration, scoring uses the latency reported by the driver, which is often inaccurate for Bluetooth devices. Calibrate first.
