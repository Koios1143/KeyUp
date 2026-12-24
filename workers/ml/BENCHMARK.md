# Measurements

Windows 11, RTX 4070 SUPER 12 GB, 64 GB RAM, torch 2.14.1 (cu130), ONNX Runtime 1.32. Measured 2026-12-23 and 2026-12-24. Other programs, including compilers at 40 to 100 % CPU, were running, so times vary; they were not measured on an idle machine. Songs and licences: `tests/ASSETS.md`. "User song" is a private 3:57 Japanese song with human word times; it is not distributed.

## Whole chain, 60 s clips

`bench/chain.py`, models unloaded before each step. Seconds, model loading included (loading in brackets). VRAM is the largest drop in free memory on the card during the step.

| Step | zh (zh_fengxian) | ja (ja_freely) | en (en_badside) | Peak VRAM |
|---|---|---|---|---|
| separate, Leap Xe + anvuew | 17.5 (1.8) | 16.8 (1.5) | 16.7 (1.4) | 2182 MB |
| detect_language, FireRedLID | 10.6 (8.9), zh | 8.5 (6.9), ja | 8.7 (7.3), en | 1790 MB |
| transcribe | FireRedASR2 20.8 (16.2) | Qwen3-ASR 1.7B 10.7 (6.5) | Cohere 2 20.1 (12.1) | 3094 / 5012 / 5854 MB |
| align, 2 or 3 models | 5.4 (3.5) | 14.1 (10.7) | 11.7 (8.6) | 1464 MB |
| melody, RMVPE + GAME large + beats | 8.3 (4.5) | 12.5 (5.9) | 10.4 (4.8) | 2678 MB |

The zh clip is hard to recognise for every model, see "Mandarin" below. At the time of this table FireRedASR2 was the default for zh; it is now Qwen3-ASR.

Full songs, separation only: 216.6 s of audio in 65.8 s, 240.6 s in 57.6 s, peak 2282 MB. Peak of Qwen3-ASR on a full song: 6090 MB.

## Melody speed

User song, 3:57. Before: 167 s, GAME on the CPU while compilers were running.

| | Time |
|---|---|
| New process | 17.9 s |
| Models reloaded | 19.5 s |
| Models already loaded | 11.3 s, 11.4 s |

GAME was the bottleneck: one 19.5 s phrase took 7.4 s on the CPU and 0.56 s on the GPU. RMVPE takes 1 to 2 s and beats 0.7 s for a whole song.

Same results? GAME is random, so runs were compared by the share of notes with a match (start within 60 ms, pitch within half a semitone). GPU against the old CPU run: 0.94 to 0.97. GPU against GPU: 0.95 to 0.99. The f0 curve is identical (all frames within 10 cents). There are no human notes for this song, so accuracy itself was only checked on a synthetic voice: 10 of 10 notes.

## Notes against the pitch curve

Share of note time where a note is more than 1 (2) semitones from the median of the pitch curve under it, after the notes are cut at the words. Two songs of the user, three runs each because GAME is random; ranges over the runs.

| | Fast song, before | After | Slow song, before | After |
|---|---|---|---|---|
| All notes, > 1 | 17.1–17.6 % | 13.0–13.9 % | 3.8–4.3 % | 1.2–1.3 % |
| All notes, > 2 | 8.8–9.6 % | 6.6–7.3 % | 0.9–1.0 % | 0.2 % |
| Without unsure notes, > 1 | 17.1–17.6 % | 5.7–7.0 % | 3.8–4.3 % | 1.2–1.3 % |
| Without unsure notes, > 2 | 8.8–9.6 % | 1.5–2.1 % | 0.9–1.0 % | 0.2 % |
| Unsure notes, share of time | not marked | 7.4–8.6 % | not marked | 0 % |
| Notes under 120 ms | 96–98 | 62–67 | 114–116 | 31–37 |
| Difficulty | 8.2–8.3 | 7.8–7.9 | 5.2 | 5.1 |

Who is right? The autocorrelation of the audio is the referee, because it uses neither model. On a synthetic voice with known pitch it was right in 96 to 98 % of the frames apart from the octave, also with a third 3 dB below; 93 % with an echo. In the fast song, where note and curve differ by more than a semitone, it supports the curve in 60 % of the frames, the note in 12 % and neither in 27 %. Most of the difference (10.6 % of note time before the cut) is one note over two or more sung pitches, then faint residue (3.3 %) and pitches that are hardly sung (1.6 %).

Damage test: 400 synthetic notes with scoops, falls and vibrato, given the exact curve. Correct notes all stay as they are. With about a quarter of them merged, shifted or detuned, the share of notes found (start within 50 ms, pitch within half a semitone) rises from 75 to 86 %, the share of right ones among the output from 85 to 96 %. The limits in `refine` were chosen on this test and the two songs, so those figures are somewhat optimistic; the clips below were not used for that.

Public clips, before the cut at the words, both sides with the new marking of unsure notes. There are no human notes for them, so the last column says how many voiced frames of the notes the autocorrelation supports within a semitone, not how many notes are correct.

| Clip | Notes | Sure notes off by > 1 | Unsure, share of time | Frames supported |
|---|---|---|---|---|
| ja_kikuo | 475 → 472 | 2.0 → 1.4 % | 3.0 → 1.8 % | 84.6 → 85.0 % |
| ja_freely | 623 → 651 | 2.7 → 1.6 % | 6.2 → 5.5 % | 82.6 → 86.5 % |
| en_badside | 414 → 442 | 3.5 → 2.2 % | 7.4 → 5.4 % | 84.5 → 88.0 % |
| zh_lambda | 1075 → 1083 | 5.6 → 5.4 % | 15.1 → 14.5 % | 77.0 → 77.5 % |
| ko_mallang | 495 → 536 | 2.1 → 1.0 % | 1.9 → 1.4 % | 86.5 → 89.3 % |
| yue_sim_light | 285 → 297 | 2.9 → 1.5 % | 1.2 → 0.7 % | 89.3 → 91.7 % |

The synthetic voice with ten known notes: 10 of 10 before and after, three seeds.

## Alignment

Start of each word (en) or character (ja) against human times, with the correct lyrics given. The user-song row removes the constant offset first; the English rows do not.

| Song | Models | Median | < 100 ms | < 200 ms | < 300 ms | Max |
|---|---|---|---|---|---|---|
| User song, 289 characters | mms-fa only | 65 ms | 69.6 % | 88.9 % | 94.5 % | 1365 ms |
| | w2v-bert-lyrics only | 60 ms | 70.2 % | 90.3 % | 96.5 % | 1140 ms |
| | wav2vec2-ja only | 65 ms | 73.4 % | 90.3 % | 96.5 % | 1269 ms |
| | **median of three** | 61 ms | 72.3 % | 92.7 % | 96.9 % | 494 ms |
| en_feel, 355 words | w2v-bert-lyrics only | 50 ms | 78.6 % | | 99.4 % | |
| | **median of three** | 41 ms | 85.6 % | | 99.2 % | |
| en_badside, 440 words | w2v-bert-lyrics only | 32 ms | 89.8 % | | 96.1 % | |
| | **median of three** | 33 ms | 88.9 % | | 95.2 % | |

- The median removes the large mistakes on the user song and helps en_feel. On en_badside it is slightly worse. These are the three songs it was tried on; there was no separate test set.
- The 26 characters that mms-fa missed by more than 220 ms: 12 are in three of the 31 lines. 14 are kanji (54 %, against 35 % of all characters), and 25 begin or follow a note of 400 ms or more (96 %, against 79 % of all). For 7 both other models are within 150 ms; the median repairs those. For 13 all three models miss in the same direction by more than 150 ms; whether the models or the reference are wrong there was not decided.
- Constant offset: -44 to -50 ms on the user song (we are early), +12 on en_feel, -10 on en_badside. It is not systematic, so nothing is corrected.
- Line times are used: mms-fa on en_badside puts 85.5 % of words within 300 ms with them and 75.5 % without. On the user song they change nothing, because the model finds the same place alone. Hints that are 8 s wrong are overruled there.
- Two models that disagree are no longer averaged. Averaging had moved zh_fengxian to a median of 3147 ms from the recogniser's times; it is now 115 ms.
- zh_marine (choir), no human times: 100 % of 112 characters within 150 ms of FireRedASR2's own times.
- Pop songs with published lyrics but no human times, mms-fa against w2v-bert-lyrics: within 300 ms for 98 % (zh_sim_dreams), 92 % (zh_sim_future), 99 % (zh_tiexue) and 94 % (yue_sim_light) of characters. This shows agreement, not correctness.

For ja and en, agreement with the recogniser's times says nothing, because those times come from the same alignment models.

## Recognition

Error rate against the lyrics published by the artists, on the lead stem. Characters for zh, yue and ko, words for en. Traditional and simplified count as the same.

| Song | Kind | Qwen3-ASR 1.7B | FireRedASR2 | Cohere 2 |
|---|---|---|---|---|
| zh_sim_dreams, 253 characters | pop | **4.3 %** | 8.7 % | 12.3 % |
| zh_tiexue, 300 | pop | **16.7 %** | 17.7 % | 29.0 % |
| zh_lambda, 996 | rap | **18.2 %** | 20.8 % | 21.7 % |
| zh_mm_04, 106 | pop, a 12th-century poem | 3.8 % | **0 %** | 80 % |
| **zh_sim_future, 247, kept aside** | pop | **6.1 %** | 16.6 % | |
| yue_sim_light, 258 | pop | 16.3 % | **8.9 %** | |
| ko_sim_melody, 347 | pop | 8.6 % | | **4.3 %** |
| en_badside | pop | 16.8 % | | **16.6 %** |
| en_feel | pop | 5.6 % | | **5.1 %** |

- The rule was fixed before zh_sim_future was opened: the zh default changes only if Qwen3-ASR is at least as good there too. It was, so Qwen3-ASR is the zh default for tier max.
- Much of the rest is homophones. By pronunciation (pinyin) Qwen3-ASR is at 3.2, 6.3, 12.4 and 2.4 % on dreams, tiexue, lambda and future.
- The lyrics of zh_lambda are a draft and may differ from what is sung.
- Cantonese and Korean: one song each, so their defaults were not changed. On `vocals` instead of `lead` the Cantonese song gives 12.8 % (Qwen3-ASR) and 4.7 % (FireRedASR2). FireRedASR2 can now be chosen for Cantonese.
- `vocals` or `lead`: no consistent winner.
- The three "sim" songs in zh and yue and the ko one come from one producer, perhaps with synthetic voices.

### Mandarin: why zh_fengxian gives so few characters

18 characters in the first 60 s, 75 in the whole 217 s, although 163 s are sung.

- The vocal stem is intact: 95th percentile -9.9 dB, against -7.0 dB for the full mix.
- Voice detection drops nothing: 0 s of loud audio were rejected. On the songs with lyrics at most 1 character is missing, 24 in the rap.
- Shorter chunks (28, 12, 7 s) and the full mix instead of the stem give 71 to 86 characters with both models.
- Three models hear 70 to 76 characters, but Qwen3-ASR and FireRedASR2 disagree on 82 % of them. On nine other Mandarin songs they disagree on 4 to 66 %; zh_mm_02 (66 %, 54 characters in 277 s) is nearly as bad.

So the processing is not the cause; the models do not understand this singing. The song has 274 notes, 3.6 for each recognised character, and the lead/backing model finds no lead singer in it, which fits slow group singing. That explanation was not verified. No setting was changed for it.

## Language detection

20 songs plus 6 kept aside, on `vocals`. "Before" is Qwen3-ASR with its own language label. It writes Japanese and Korean in the right script but labels singing "English", so the worker now goes by the script.

| | 20 songs | 6 kept aside | Per song, model loaded |
|---|---|---|---|
| FireRedLID | 19 | 6 | 2.1 s |
| Qwen3-ASR 1.7B, before | 12 | | 7.2 s |
| Qwen3-ASR 1.7B, now | 18 | 6 | 8.5 s |
| Qwen3-ASR 0.6B, now | 18 | 6 | 7.9 s |

- FireRedLID misses the Korean choir. Qwen3-ASR misses the choir and the Cantonese song, which it takes for Mandarin. Comparing its confidence with Cantonese and Mandarin forced did not separate the two safely.
- There was only one Cantonese song.

## Not tested

- Hokkien: one 1933 record without reference; treat as unproven.
- Real Cantonese singers, and Cantonese songs written in standard Chinese.
- Whisper large-v3 for recognition, and the models that were never downloaded: Cohere 2 Nano, GAME medium and small. Their memory figures in `models.json` are estimates, as are those of Qwen3-ASR 0.6B, Kim and all `ram_mb`.
- Separators were not compared on songs with real stems.
