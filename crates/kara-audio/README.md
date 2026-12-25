# kara-audio

原生舞台音訊引擎：同步播放分軌、變調變速、多支麥克風、監聽效果、音高與評分、延遲校正、錄音。供 console 與 desktop 模式使用。

## 介面

- `Engine::new(&AudioSettings)` 開啟裝置與執行緒。缺裝置也能啟動，`status().missing` 會列出，插上後自動接回。
- `StageAudio` trait：`load`、`unload`、`play`、`pause`、`seek`、`set_transport`、`set_mics`、`set_mic_fx`、`set_mic_gain`、`set_singers`、`finish`、`position_ms`、`events`。全部是 `&self`，任何執行緒都能呼叫。
- `Engine` 另有 `configure`、`status`、`mic_levels`、`set_scoring`、`calibrate`、`start_recording` / `stop_recording`。
- `list_devices()`；`calibrate(&settings, mic_id, level_db)` 給沒有常駐引擎的情況使用。
- `OfflineEngine`：同一套程式碼，不開裝置，逐格計算。測試用。
- `take`：把錄音做成可以聽的檔案，見下方。
- `SongPaths`：`from_song`（資料庫的歌）或 `from_dir`（`instrumental/lead/backing/vocals/original.*`）。沒有分軌時播 `original`。

`set_transport` 只在位置與上一次推算相差超過 120 ms 時才跳轉，所以可以直接轉送伺服器廣播。要精確跳轉用 `seek`。

`set_singers` 給每支麥克風一個或多個聲部。幾個人共用一支時，每個聲部各自評分，只算自己的句子，`Ended` 也各有一份結果。`Pitch` 事件的 `part` 是當時輪到的人；兩句之間算給時間最近的那一句。更改名單時，留下來的聲部保留分數。

## 外部麥克風（手機）

`add_external_mic(id, label, part)` 回傳 `ExternalMic`，聲音用 `push(samples, sample_rate, Capture { index, at_ns })` 送入，丟掉它就移除。之後與接在主機上的麥克風走同一條路：效果、音量、評分、錄音。

- `index` 是第一個樣本的編號，用來發現遺失與亂序；`at_ns` 是收音時間（`clock_ns()`）。沒有 `at_ns` 時以最快的封包當作零延遲，評分會晚這麼多。
- 等待時間依封包到達的不規則程度自動調整，最多 150 ms。變長或變短時，一次剪接一個聲音週期，不改變音高。時脈差以 ±0.3 % 內的取樣率微調補償。
- 沒收到的聲音以前一個週期延續，60 ms 內淡出。
- 每支各自計算延遲，評分與錄音都依各自的延遲對齊。`status().external` 有延遲、抖動、時脈差、補出的長度。
- 加入與離開不影響其他麥克風。離開後同一個 id 回來會延續分數；沒回來但唱超過五秒仍列入結果。
- 預設不從喇叭播放。`set_mic_speaker(id, Some(SPEAKER_DB))` 開啟，`MonitorMode::Off` 時仍無聲。從喇叭播放時套用防嘯叫，能多留一些音量，但不保證任何音量都不嘯叫。

模擬網路的結果（從收音到混音器，8 ms 封包、10 ms callback，含 4 ms 網路延遲）：無抖動 24 ms、一般 Wi-Fi 抖動 34 ms；遺失 5 % 時最弱的 8 ms 仍有 66 % 音量；中斷 300 ms 後 2 秒內回到原本的延遲；時脈差 150–200 ppm 跑十分鐘，延遲變化不到 1 ms。

## 錄音

`start_recording` 之後，每支麥克風各寫一個 `{name}-1.flac`、`{name}-2.flac`……：單聲道、48 kHz、16 位元，沒有伴奏與效果，有套用麥克風音量。`stop_recording` 回傳檔案、速度與每一段的 Key。

- 檔案第 t 秒是歌曲的 `t × 1000 × rate` 毫秒，以歌手當時聽到的位置為準。每支麥克風扣除自己的延遲；模擬環境裡與歌曲相差不到 1.2 ms。
- 跳段、重唱與循環會覆蓋原來的位置，暫停不留下任何東西，沒唱到的地方是靜音。
- 中途改變速度，或載入另一首歌，會從頭錄起。改變 Key 記在 `keys`，重唱過的段落以最後一次為準。
- 中途加入的麥克風也有檔案。`set_recorded_mics` 沒列出的不錄；中途移除時，已錄的部分也丟掉。
- `heard_ms` 是音量超過 −45 dBFS 的時間，用來判斷有沒有人唱。
- 錄音期間資料夾裡有 `.pcm.part` 暫存檔，每支麥克風每分鐘約 6 MB，結束時刪除。程式異常結束會留下來。

## 輸出（`take`）

不開裝置，邊讀邊寫，不會把整首歌放進記憶體。輸出都是 48 kHz、16 位元的 FLAC，從歌曲開頭起算，完成後才以正式檔名出現。`progress` 回傳 false 就取消。

- `stem`：一條分軌，套用演唱時的 Key、速度與該檔的音量修正。Key 與速度都是原本的時候，內容不變。
- `voice`：一段錄音加上效果，結尾包含殘響與回音。
- `mix`：分軌與人聲合成一個檔案。每段人聲有自己的效果、音量、時間調整與出聲範圍；範圍在效果之前套用，所以回音會自然結束。`fill` 的範圍以 1 倍音量加入原唱。最後經過限幅器，不會破音。
- `level_db`、`song_level_db`、`suggest_gain_db`：以 BS.1770 的響度（LUFS）比較人聲與伴奏，建議讓人聲比伴奏高 1.5 dB，限制在 −12 到 +18 dB。量的是加效果前的聲音。

四分鐘的歌、兩段人聲、三條分軌，混音約 3 秒，變調或變速時約 6 秒（release，合成的聲音）。

## 人聲效果

- 效果在 `kara_dsp::voice`，每支麥克風一組。`set_mic_fx`、`set_mic_gain` 立即生效；`set_mics`、`configure` 只有裝置、聲道或麥克風清單改變時才重開裝置。
- 評分、音高與錄音永遠使用乾聲。
- `MonitorMode::Hardware`：歌手直接從介面聽到自己，所以只輸出回音、殘響與和聲。修音與變聲聽不到，`status().voice_change_audible` 為 false，介面應說明。
- `MonitorMode::Software`：全部可用。修音或變聲開啟時監聽再晚 20 ms（`voice_change_latency_ms`）。
- 防嘯叫（`voice::FeedbackGuard`）在效果鏈最前面，不增加延遲，不影響評分。`AudioSettings.feedback_guard` 為 `None` 時自動：從喇叭播出的人聲開啟；輸出是耳機，或 `Hardware` 監聽的本機麥克風則關閉。耳機依系統回報的類型或裝置名稱判斷，外接混音器後面接什麼無法得知。開始與結束各送一次 `AudioEvent::Feedback`。
- 錄音沒有效果，修音與變聲在輸出時才套用。
- 修音、和聲、對拍回音使用 `SongPaths` 的 `musical_key`、`bpm`（`from_song` 會帶入）與譜面。

試聽各預設：`cargo run -p kara-audio --example fx_demo -- <輸出資料夾>`

## 架構

內部固定 48 kHz，每 64 格算一次。解碼 → 記憶體 → deck 執行緒（循環、變調變速，預先準備約 85 ms）→ 播放 callback（混音、麥克風、人聲效果、限幅）→ 分析執行緒（漏音、音高、評分、補唱、錄音）。callback 內沒有鎖、配置或 I/O。音量、暫停、跳轉立即生效；變調變速約 85 ms 後聽到。

- `position_ms()` 是現在聽到的位置。音高時間已扣除播放、收音與消除漏音的延遲。
- Windows 先用 `IAudioClient3`（驅動提供的最短週期）或獨佔模式，失敗時改用 cpal 共用模式。其他平台用 cpal。
- 每支麥克風依時間戳記持續微調取樣率，補償收音與播放裝置的時脈差。
- 變調變速使用內附的 signalsmith-stretch（MIT，`native/`）。改過相位內插與泛音間距估計：原版在低音會偏 10–30 音分，且人聲共振峰會跟著音高移動。改動處都有 `Modified/Added for kara-audio` 註解。

## 測試

```
cargo test -p kara-audio --lib          # 不開任何音訊裝置
cargo test -p kara-audio --lib -- --ignored --nocapture pitch_error   # 各音高的變調誤差
cargo test --release -p kara-audio --lib -- --ignored --nocapture how_fast   # 輸出檔案要多久
cargo run --release -p kara-audio --example devices -- --probe        # 開預設裝置一秒，印出延遲
cargo run --release -p kara-audio --example play -- <資料夾> --key 2 --default-mic
```

## 接擴大機時的評分（`tests/wirings.rs`）

`cargo test -p kara-audio --test wirings` 用合成歌聲檢查四種接法，並確認麥克風不影響輸出。下表是 `-- --ignored recorded_singers` 的平均總分：12 段 Vocadito 真人清唱，加上模擬的空間（RT60 0.35 秒）與 120 ms 的電視延遲。不是實機錄音。

| 接法 | 情況 | 平均 |
|---|---|---|
| 對照 | 一支麥克風，沒有其他聲音／唱別首歌 | 96.0／4.4 |
| 每支一路 | 兩人齊唱，第一位 | 88.5 |
| 每支一路 | 另一位唱別的：第一位／另一位 | 84.7／6.6 |
| 混成一路 | 一人，輕回音／強回音 | 85.7／73.0 |
| 混成一路 | 一人，強回音，音樂一樣大聲／大 6 dB | 70.7／64.3 |
| 混成一路 | 沒人唱／唱別首歌 | 1.5／4.8 |
| 混成一路 | 兩人同一個分數：齊唱／差八度／三度和聲 | 89.9／67.8／19.9 |
| 收現場 | 歌聲比音樂 +6／0／−6 dB | 77.5／74.7／67.9 |
| 收現場 | +3 dB 且導唱開著 | 64.6 |
| 收現場 | 沒人唱／唱別首歌 | 0.2–2.0／約 4 |

個別歌曲差距很大：收現場聲音時最多低 55 分，導唱開著時最多低 79 分。

## 已知限制

- 不能讀 Opus / WebM，匯入時要先轉 FLAC。
- 監聽模式 Software 會有一個來回的延遲。
- 改變 Key 的時間點記錄得比實際聽到早最多約 60 ms。
- 手機的等待時間改變時，消除漏音需要重新適應片刻。
- 外部麥克風不能用 `calibrate` 量測；手機系統沒回報的收音延遲不會算進去。
- ASIO 需要自行取得 Steinberg SDK，並以 `--features asio` 編譯，未測試。
- 麥克風設為系統預設時，執行中更改系統預設不會跟著換；播放裝置會。
- 播放中的歌曲以 16 位元放在記憶體，四分鐘三軌約 140 MB。
- 沒有校正時，評分使用驅動回報的延遲，藍牙裝置常常不準。請先校正。
