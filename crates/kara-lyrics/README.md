# kara-lyrics

Finds lyrics, checks them against speech recognition, and prepares them for alignment and display.

```rust
let lyrics = LyricsService::new(LyricsConfig { cache_dir: Some(dir), ..Default::default() })?;
let query = SongQuery::new(title, artist).duration(ms);      // or SongQuery::from_video_title
let found = lyrics.gather(&query, 6).await;                   // search + fetch, all sources at once
let mut best = lyrics.choose(&found.lyrics, &heard, lang, Some(ms));
let v = &mut best.verification;                               // lines, conflicts, verdict …
lyrics.annotate(&mut v.lines, lang, Some(&v.heard));          // tokens, ruby, roman
```

| Need | Call |
| --- | --- |
| Let the user pick | `search_all` (ranked hits plus a status per source), then `fetch` |
| Pasted or uploaded lyrics | `from_text` (format is detected) |
| Compare one text | `verify` → `Accept`, `Patch` (repaired) or `Reject` (lines come from recognition) |
| File without title | `query_from_file_name`; if `None`, `identify(heard, lang, duration)` |
| No lyrics at all | `from_heard` |
| Which reading is sung | `sung::choices` after alignment, scores from the aligner, `sung::decide`, `sung::apply` |
| Import / export | `formats::{parse, parse_auto, write}`, `export_chart` |
| Traditional ↔ Simplified | `convert_script` |

`identify` sends 3–5 short recognised phrases (never audio) to NetEase and Kugou, the sources that can
search inside lyrics, and compares whole texts. Fill in the title unasked only from
`confidence >= IDENTIFIED`; when `artist_uncertain`, treat the artist as a suggestion.

Formats: LRC, enhanced LRC, YRC, QRC, KRC, TTML (AMLL), ASS, SRT, UltraStar.

Lyrics come from strangers, so every format and source has the same bounds (`formats::limits`): 512 KB of
text, 2,000 lines, 500 characters a line, 100,000 in all, 50 time tags per LRC row. Beyond them parsing
fails; names, credits and translations are cut at 500 characters. The largest of 3,539 real word-timed
files has 213 KB. `verify` rejects comparisons no song needs with `Reason::TooLarge`.

`choose`, `verify` and `annotate` are CPU-bound; call them in `spawn_blocking`. `VerifyOptions::cancel`
stops `verify_with` (`Reason::Cancelled`).
The CC BY 4.0 Cantonese data must be credited in the app; see `NOTICE.md`.

## Tests

```
cargo test -p kara-lyrics
cargo test -p kara-lyrics --test calibration -- --nocapture                      # score spread; KARA_SEED=n for other songs
cargo test -p kara-lyrics --test live -- --ignored --nocapture --test-threads 1  # needs network
```

All test lyrics were written for this project except the short 魔王魂「シャイニングスター」 excerpt in
`closing_punctuation_is_standalone` (作詞・作曲: 森田交一, free download at
<https://maou.audio/14_shining_star>).

## Limits

- Searching by lyric text is not possible on LRCLIB and AMLL, and QQ refuses it at present.
- Thresholds are calibrated on synthetic songs and errors, not on real recordings.
- Cantonese songs written in standard Chinese look like Mandarin; pass `Lang::Yue` when known.
- Taiwanese Hokkien readings are best effort, and its lyrics are never rejected automatically.
- QQ search often refuses anonymous requests (code 2001, reported as rate limited); its lyric endpoint works.
- NetEase, QQ and Kugou are unofficial and may stop working; the others are unaffected.
- A line that nobody heard next to an instrumental break only gets a guessed time (low confidence).
- `embed-ja` (default) adds the IPADIC dictionary to the binary. Without it, set `KARAOKE_JA_DICT` to a
  lindera dictionary folder. `--no-default-features --features embed-ja-unidic` embeds UniDic
  (lindera-unidic / unidic-mecab 2.1.2) instead; the reading field of `Token::details()` is
  detected from its layout, so either dictionary works without rebuilding `ja.bin`.

`tools/build_data.py` rebuilds `data/`.
