# 介面文案

`zh-Hant` 是原稿，型別也以它為準。改文案時四種語言一起改：缺少或多出的鍵會讓 `pnpm check` 失敗，參數或行數不同會讓測試失敗。

- `{name}` 是參數。`{n|song|songs}` 依 `n` 是不是 1 選前者或後者，給英文用；中文與日文不需要。
- 用程式組合文字時，標點用 `common.sep`（、，：。（）），不要寫死在元件裡。英文的 `comma`、`colon` 等已含空格。
- 日期、數字與相對時間用 `lang()`，不要寫死 `zh-Hant`。
- 不要在模組載入時就呼叫 `t()` 存成常數，換語言後不會更新。改成函式。
- 不翻譯的內容：歌名、歌手、歌詞、模型名稱、伺服器主控台與記錄檔。

## 用詞

| 繁中 | 简中 | English | 日本語 |
|---|---|---|---|
| 點歌 | 点歌 | Request／Add to queue | 予約 |
| 插播 | 插播 | Play next | 割り込み予約 |
| 待唱清單 | 待唱列表 | Queue | 予約リスト |
| 切歌 | 切歌 | Skip | 演奏停止 |
| 重唱 | 重唱 | Restart | 最初から |
| 原唱 | 原唱 | Lead vocals | ガイドボーカル |
| 伴奏 | 伴奏 | Instrumental | 伴奏 |
| 和聲 | 和声 | Backing vocals | コーラス |
| 舞台 | 舞台 | Stage | ステージ |
| 遙控 | 遥控 | Remote | リモコン |
| 歌單 | 歌单 | Playlist | マイリスト |
| 收藏 | 收藏 | Favorite | お気に入り |
| 練習這句 | 练习这句 | Practice this line | このフレーズを練習 |
| 音高 | 音高 | Pitch | 音程 |
| 原 Key | 原调 | Original key | 原曲キー |
| 半音 | 半音 | Semitone | 半音 |
| 評分 | 评分 | Scoring | 採点 |
| 演唱者 | 演唱者 | Singer | 歌う人 |
| 訪客 | 访客 | Guest | ゲスト |
| 擁有者 | 所有者 | Owner | オーナー |
| 匯入 | 导入 | Import | 追加 |
| 簡易模式 | 简易模式 | Simple mode | かんたんモード |
| 主機 | 主机 | Host | ホスト |
| 嘯叫 | 啸叫 | Feedback | ハウリング |
| 讀音 | 注音 | Readings | ふりがな |
| 羅馬拼音 | 罗马音 | Romanization | ローマ字 |
