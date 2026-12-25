# kara-server

REST、WebSocket、房間、帳號、成績與靜態檔。執行檔 `karaoke-server`；函式庫 `kara_server::run(ServerConfig) -> ServerHandle` 供桌面程式內嵌。

## 示範模式（前端開發用這個）

```powershell
karaoke-server.exe --demo --port 7801 --data .cache/demo-<名稱>
```

自己編譯：在專案根目錄執行 `cargo run -p kara-server -- --demo --port 7801 --data .cache/demo-<名稱>`。
除錯版直接從 `web/dist` 讀網頁檔；release 版才會內嵌。
每個人用自己的 `--port` 和 `--data`，才不會互相影響。

| 旗標 | 用途 |
|---|---|
| `--demo` | 12 首合成歌曲（六種語言、合唱、注音、翻譯、衝突）、5 個帳號、三個月的虛構成績、模擬匯入 |
| `--demo-setup` | 停在首次設定畫面 |
| `--demo-native` | 模擬原生音訊：伺服器自己送出音高、即時分數與成績，不需要麥克風 |
| `--dev-proxy http://localhost:5173` | 網頁轉給 Vite，API 留在伺服器 |

- 音檔第一次啟動時在背景合成，一分鐘內完成；完成一首就會收到 `song_updated`，`readiness.playable` 變成 true。有 ffmpeg 時會再產生一半歌曲的背景影片。
- 帳號：主人（擁有者，無 PIN）、小夜、阿哲、Mina、鎖定測試（PIN 1234）。
- 第二首歌有 3 個歌詞衝突。匯入網址含 `fail` 會失敗，含 `confirm` 或 `unknown` 會請人核對，搜尋「沒有」回空結果，搜尋 `offline` 回離線錯誤。
- 資料在 `<data>/demo`，刪掉就會重建。
- Vite 端設定 `server.proxy = { '/api': { target: 'http://127.0.0.1:7801', ws: true } }`，或反過來用 `--dev-proxy`。

## 用戶端要知道的事

完整 API 在 `/api/v1/docs` 與 `/api/v1/openapi.json`。以下是型別看不出來的規則。

**連線**
- WebSocket 在 `/api/v1/ws`。加上 `?client=<每個分頁一個隨機字串，8 字以上>`，斷線重連會保留同一個 `member_id`；沒帶時以帳號加裝置類型認人。
- 關閉碼：4401 憑證無效，要重新登入；4400 Hello 不被接受；4403 被移出房間；4410 房間已關閉。4400、4403、4410 關閉前會先送 `error`，不要自動重連。
- `room` 給 null 是這台主機的本機房間。從網際網路來的訪客必須給房號。`POST /rooms/{code}/code` 換新房號，裡面的人不受影響。
- `stage` 只能在主機上，或由成員以上開啟。
- 房間狀態只保證送達最新一份；音高與即時分數在網路塞住時會丟棄。
- 存成績時若獲得徽章，房間會收到 `badge_earned`，每個徽章一則，順序早於 `result`。單人練唱的成績（沒有 `room_id`）只送到本人所在的房間。
- `job` 與 `room_state` 的先後順序不固定。

**待唱清單**
- `room_state` 帶最近 30 筆 `history`。移除、清空、換序可以用 `undo_queue` 復原。
- `Room.party` 是派對規則，設定改變時立即廣播。
- 點歌失敗的代碼：`queue_duplicate`、`queue_limit`、`queue_full`、`queue_locked`、`song_not_ready`。

**線上房間**
- `set_member` 不帶 `member_id` 就是自己。主持人能排別人的順序、關別人的麥克風，不能替別人開。
- `remove_member`：五分鐘內不能再加入，以帳號與重連碼認人。沒有帳號的訪客換一個分頁仍進得來。
- `close_room` 只能用在線上房間。房間數量達上限時回 `room_limit`。
- `pitch` 與 `live` 的 `member_id` 是送出的人；主機的原生音訊為 null。
- `ServerInfo.ice_servers` 只有不需要密碼的項目。完整清單在 `welcome.ice_servers`，只給登入後進到線上房間的人。

**播放**
- 流程：`idle → ready`（4 秒，或收到 `play`）`→ singing → result`（`party.show_result_ms`）`→` 下一首。準備中按 `pause` 會取消自動開始。
- 本機房間的 `room.host` 就是負責發出聲音的舞台。`host` 不是自己時只顯示畫面，不要播放聲音。`ServerInfo.native_audio` 為 true 時，任何網頁都不播放聲音。
- 舞台每秒送 `position`。`playing: false` 代表還在載入或緩衝：只修正位置，不會變成暫停。使用者按暫停要送 `pause`。舞台自己的播放位置與 `transport` 差 500 ms 以上才需要跳轉。
- 線上模式各自播放，以伺服器時鐘為準。所有參加者都送出 `finished`，或第一份之後 6 秒，就公布成績。
- `chain` 模式的延後時間從 `GET /rooms/{code}/chain` 取得：依 `order` 累加每個人的 `latency_ms`（未回報時以 120 ms 計）。
- `finished` 的成績由伺服器補上歌手、Key、個人最佳並存檔，不必再呼叫 `POST /performances`。

**原生音訊**
- `POST /audio/calibrate` 量目前的裝置且信心 ≥ 0.5 時，伺服器會自動存入 `audio.round_trip_ms`。請求指定了別的裝置時只回傳結果，由用戶端連同裝置一起 `PATCH /settings`。
- 喇叭斷線又沒有替代裝置時，歌曲會暫停並送出 `error`（`audio_device_unavailable`）。裝置回來後按播放繼續，不會自動出聲。
- 音檔有問題但仍能播放時送出 `error`（`unsupported_format`）。

**麥克風效果**
- `set_mic_fx`、`set_mic_gain`：正在用這支麥克風的人，或能管理房間的人才能送；超出範圍的值會被限制。結果在 `room_state` 的 `mics`，拉滑桿時建議每 50 ms 最多送一次。
- 歌手設定了 `singer.fx` 時，從準備到唱完套用到他的麥克風，之後還原。這段時間他自己的調整會存進 `singer.fx`；別人的調整只到這首歌結束。
- 手機當麥克風時，`mics` 多一支 `phone-<member_id>`，狀態在 `phone_mics`，不寫進設定。`set_phone_mic` 的 `speaker`（預設關閉）由本人或能管理房間的人切換，`muted` 只有後者能改。沒有原生音訊時切換喇叭會收到 `feature_disabled`。
- 其他情況的調整就是麥克風本身的設定，幾秒內寫進設定檔。線上房間沒有共用麥克風，由各自的瀏覽器套用 `singer.fx`。

- 音量與裝置狀態在 `GET /audio/status`，`levels` 是每支麥克風的即時音量。

**帳號**
- `ProfileStats.xp` 是目前這一級累積的量，`xp_next_level` 是這一級需要的量，兩者相除就是進度。
- 訪客帶著自己的憑證呼叫 `POST /profiles` 會就地變成成員，成績保留。
- 不評分的演唱不留紀錄，也沒有經驗值。同意錄音的人例外：會有一筆 `score` 為 null 的紀錄，讓錄音有地方附加。
- 誰會被錄音見 `docs/CONTRACTS.md` 的「Recording consent and deletion, feature switches」，規則在 `src/recording.rs`。麥克風之間的串音無法分開：站得很近時，別人的聲音仍可能進到同意者的麥克風。
- `GET /songs/{id}/leaderboard?since=<毫秒>` 只算這個時間之後的成績。
- 演唱紀錄列表的 `score.trace` 是空的，單筆查詢才有。
- 沒有 PIN 的擁有者只能在主機上登入。
- 來源、房號、核准、PIN、播放權限與各種數量上限，見 `docs/CONTRACTS.md` 的「Origins, accounts and permissions」。

**匯入**
- YouTube 與 Bilibili 以外的網站、主機上的檔案路徑，只有擁有者能匯入。`party.can_import` 不允許時，匯入、上傳與解析網址都收到 `forbidden`。數量限制只套用在訪客。
- `POST /import/resolve?detail=true` 會展開播放清單；`POST /imports/batch` 一次送多首，無法匯入的項目會變成一筆失敗的工作。
- `mode: "simple"` 只有音樂、影片與歌詞，不跑模型也不評分。`temporary: true` 是一次性點歌，24 小時後刪除，不留紀錄。
- 新歌要由匯入的人或擁有者核對後才進歌曲庫（`import.confirm`：`always`、`unsure`、`never`）。內容在 `ImportJob.review`，處理不會停下來等。
  `POST /imports/{id}/confirm`、`POST /imports/confirm`（多首）、`POST /imports/{id}/search`（手動找歌詞）。訪客只收得到自己那一份 `review`。
- 曲庫裡的歌歌詞不對時：`GET /songs/{id}/review`、`POST /songs/{id}/lyrics/search`、`/fix`、`/fix/undo`，內容與匯入確認相同，限成員與擁有者。
  新歌詞完成前仍唱原本的，有人正在唱時等唱完才換。訪客只能用 `/report` 回報，歌會列在「待檢查」。
  修正一律在存放歌曲的這台電腦處理，不交給運算主機。
  沒核對的歌不在 `/songs`，但仍可用編號讀取、加入待唱清單。`DELETE /imports/{id}` 會連同沒核對的歌一起刪除；歌在待唱清單或播放中時回 `conflict`。
- 由運算主機處理的歌在現場這台核對：主機只轉交內容，`compute/remote.rs` 保存答案，連不上時稍後再送。
- `needs_info` 有值時可用 `POST /imports/{id}/info` 補上歌名；工作不會停下來等。
- 大檔案與 `.kara` 用 `/uploads/resumable` 分段上傳，斷線後從伺服器回報的位置接續。
- `POST /imports/{id}/retry` 可帶 `mode` 或 `local: true`（改在這台處理）。

**編輯**：`GET /songs/{id}/chart` 的 `ETag` 是版本。`PUT` 帶 `If-Match` 時，別人已改過就回 409 `conflict`，不覆寫；不帶時直接存。處理衝突（`POST …/conflicts/{cid}`，回應帶新的 `ETag`）與換歌詞（`POST …/lyrics/apply`）相同；換歌詞的工作執行中若有人存檔，工作以 `conflict` 失敗並保留對方的內容。還沒對時的句子把開始與結束都填 0。譜面的 `offset_ms` 原樣存取，用戶端自己加到時間上。

**檔案**：歌曲檔的網址加 `?v=<任意版本>` 才會永久快取，建議用 `Asset.bytes`。

## 維護（設定頁）

- `GET /tools?check=true` 查新版，`POST /tools/{id}/update` 在背景更新，進度在 `updating`；`rollback` 換回上一版。
- `GET /storage` 各類檔案的大小，`POST /library/rescan` 重新讀取曲庫，`GET /models/tiers` 各等級使用的模型，`DELETE /models/{id}/download` 停止下載。
- API 憑證（`/tokens`）只有在 `features.public_api` 開啟時有效，建立時顯示一次。`read` 只能讀取與觀看；`control` 等同成員。擁有者建立的憑證也沒有擁有者權限，也不能管理帳號與憑證。
- 備份與還原（`/backup`）：格式、PIN 的取捨與兩種還原方式見 docs/CONTRACTS.md「Backup and restore」。`backup.rs` 負責檔案與套用，`api/backup.rs` 負責上傳、確認與設定。每天的備份由 `lib.rs` 的 `maintenance` 每小時檢查一次。資料庫多了和帳號有關的欄位或表格時，要一起加到 `backup.rs`。

## 運算主機

沒有顯示卡的電腦可以把製作歌曲交給另一台。在主機開啟 `PATCH /compute/share {"enabled": true}` 並用 `POST /compute/share/code` 取得配對碼，現場電腦以 `POST /compute/host {url, code}` 配對。

- 唱歌、清單與手機遙控都在現場電腦上。主機只負責跑模型，完成後把歌曲傳回來。
- 連不上時工作停在 `waiting_for_host` 並自動重試，也可以用 `retry` 改成簡易模式或在這台處理。上傳與下載都能續傳，重新啟動後繼續。
- 出門前用 `POST /compute/host/sync {playlist_ids}` 把歌單整份抓到現場電腦。
- 建議走 Tailscale 之類的私人網路並使用 http 網址：主機的自簽憑證無法由另一台驗證。
- 重新處理與套用歌詞不會送到主機，只在本機執行。
- 憑證不會出現在設定回應裡；換網址要重新配對。

## 安裝與對外

- 首次設定只能在主機上做，或帶 `--headless` 時印在主控台的設定碼。
- 忘記擁有者的 PIN：在主機執行 `karaoke-server --reset-owner-pin`。
- 自簽憑證機構每次安裝各自產生，並限制只能簽區域網路位址。安裝步驟在 `GET /api/v1/tls`。
- 用反向代理對外時設定 `network.public_url`。用純 TCP 通道時一定要加 `--untrusted-loopback`，否則外部連線會被當成主機本人。
- 反向代理不在本機時要用 `--trusted-proxy <位址>` 列出，否則經過它的人都視為外部。很多人共用的位址（Docker 的閘道、別台電腦上的純 TCP 通道）用 `--shared-address` 標出，一律視為外部。
- 輪播背景在 `<資料夾>/backgrounds/`，清單是 `list.json`。影片以 FFmpeg 轉成 H.264 的 MP4；沒有 FFmpeg 時 MP4 與 WebM 只讀檔頭、原樣使用，播不出來的由舞台跳過。
- 只接受 localhost、區網位址、`karaoke.local`、本機名稱與 `public_url` 的 Host；其他名稱用 `--allow-host`。

## 結構

`api/` 路由，`rooms/state.rs` 房間規則（無 I/O），`rooms/outbox.rs` 送出佇列，`services.rs` 與其他模組的邊界，`adapters/` 實際接線，`compute/` 運算主機（`share` 是提供運算的一方，`remote`、`sync` 是使用的一方），`demo/` 示範資料，`security.rs` 來源檢查與身分，`net.rs` 監聽埠與 mDNS。

## 測試

```powershell
cargo test -p kara-server
```

## 已知限制

- Vite 熱更新的 WebSocket 不經過 `--dev-proxy`，由瀏覽器直接連 Vite。
