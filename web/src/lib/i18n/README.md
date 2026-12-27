# Interface text

`zh-Hant` is the source text, and the types follow it too. When changing text, change all four languages together: a missing or extra key makes `pnpm check` fail, and a different set of parameters or number of lines makes the tests fail.

- `{name}` is a parameter. `{n|song|songs}` picks the former or the latter depending on whether `n` is 1, for use in English; Chinese and Japanese do not need it.
- When combining text in code, take the punctuation from `common.sep` (`and`, `comma`, `colon`, `stop`, `open`, `close`) instead of hardcoding it in a component. The English `comma`, `colon` and so on already include the spaces.
- Use `lang()` for dates, numbers and relative times; do not hardcode `zh-Hant`.
- Do not call `t()` when a module loads and store the result as a constant, because it would not update when the language changes. Use a function instead.
- Not translated: song titles, artists, lyrics, model names, the server console and log files.

## Terms

| 繁中     | 简中     | English               | 日本語             |
| -------- | -------- | --------------------- | ------------------ |
| 點歌     | 点歌     | Request／Add to queue | 予約               |
| 插播     | 插播     | Play next             | 割り込み予約       |
| 待唱清單 | 待唱列表 | Queue                 | 予約リスト         |
| 切歌     | 切歌     | Skip                  | 演奏停止           |
| 重唱     | 重唱     | Restart               | 最初から           |
| 原唱     | 原唱     | Lead vocals           | ガイドボーカル     |
| 伴奏     | 伴奏     | Instrumental          | 伴奏               |
| 和聲     | 和声     | Backing vocals        | コーラス           |
| 舞台     | 舞台     | Stage                 | ステージ           |
| 遙控     | 遥控     | Remote                | リモコン           |
| 歌單     | 歌单     | Playlist              | マイリスト         |
| 收藏     | 收藏     | Favorite              | お気に入り         |
| 練習這句 | 练习这句 | Practice this line    | このフレーズを練習 |
| 音高     | 音高     | Pitch                 | 音程               |
| 原 Key   | 原调     | Original key          | 原曲キー           |
| 半音     | 半音     | Semitone              | 半音               |
| 評分     | 评分     | Scoring               | 採点               |
| 演唱者   | 演唱者   | Singer                | 歌う人             |
| 訪客     | 访客     | Guest                 | ゲスト             |
| 擁有者   | 所有者   | Owner                 | オーナー           |
| 匯入     | 导入     | Import                | 追加               |
| 簡易模式 | 简易模式 | Simple mode           | かんたんモード     |
| 主機     | 主机     | Host                  | ホスト             |
| 嘯叫     | 啸叫     | Feedback              | ハウリング         |
| 讀音     | 注音     | Readings              | ふりがな           |
| 羅馬拼音 | 罗马音   | Romanization          | ローマ字           |
