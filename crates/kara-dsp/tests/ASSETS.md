# 錄音素材

`tests/real_pitch.rs` 和 `tests/real_scoring.rs` 使用真人歌聲。錄音不放進 repo，預設讀 `KaraokeDev-env/assets`（相對於本套件的 `../../../KaraokeDev-env/assets`），可用環境變數 `KARA_TEST_ASSETS` 改位置。需要錄音的測試都標了 `#[ignore]`，平常的 `cargo test` 不會執行。

```
cargo test --config profile.dev.package.kara-dsp.opt-level=3 -p kara-dsp --test real_pitch --test real_scoring -- --ignored --nocapture --test-threads 1
```

| 資料夾 | 內容 | 來源 | 授權 | 大小 |
|---|---|---|---|---|
| `vocadito/` | Vocadito：40 段無伴奏獨唱、29 位歌手、7 種語言，含人工校正的音高與兩位標註者的音符 | https://zenodo.org/records/5578807（下載 58.5 MB，SHA-256 `e0d6b99d3f9c594afe5ae5c4d7bdacebe569e53b809e90b89d1c771c4f9990e3`） | CC BY 4.0（Zenodo 頁面標示） | 73 MB |
| `backing/en_feel.wav` | Cortez〈Feel (Stripped)〉第 40–85 秒的伴奏（已先用分離模型去除人聲） | https://www.jamendo.com/track/1481500/feel-stripped，早已在素材夾，這次沒有下載 | CC BY（JamendoLyrics 資料集的 CSV 標示） | 8 MB |
| `backing/en_badside.wav` | Rxbyn〈Bad Side〉第 40–85 秒的伴奏，同上 | https://www.jamendo.com/track/1556580/bad-side，早已在素材夾 | CC BY（同上） | 8 MB |
| `speech/speech_0..4.wav` | 說話聲。本機用 Windows 內建語音（Hanhan、Zira、Haruka、Huihui、David）念自己寫的句子產生 | 本機產生 | 自製文字；語音不散布 | 10 MB |

Vocadito 引用：R. M. Bittner 等人，*vocadito: A dataset of solo vocals with f0, note, and lyric annotations*，2021。

## 自己匯入的歌

`tests/real_songs.rs` 讀已匯入的歌曲資料夾（`chart.json`、`f0.json`、`lead.flac`），只讀不寫，內容不放進 repo。需要 PATH 裡有 ffmpeg。

```
KARA_TEST_SONGS="歌曲資料夾一;歌曲資料夾二" cargo test --config profile.dev.package.kara-dsp.opt-level=3 -p kara-dsp --test real_songs -- --ignored --nocapture
```

分離出來的主唱有殘響和雜訊，偵測會比真的麥克風差；`the stored pitch line` 那一行直接用存好的音高線當演唱者，排除這個影響。

## 調整與報告分開

歌手編號單數的 22 段（`Split::Tune`）用來選常數，雙數的 18 段（`Split::Report`）只用來報告。同一位歌手不會同時出現在兩邊。

## 限制

- 平均音高最高 65（F4），單音最高約 A4。更高的女聲是把錄音加速得到的，共鳴也跟著變高，不等於真的女高音。
- 音高標註由 pYIN 產生再由人校正，不是喉頭儀。
- 漏音是把伴奏通過模擬房間後混入，不是真的喇叭和麥克風。
