# 舞台

演唱畫面。`pages/stage/Page.svelte` 只負責掛上 `ui/View.svelte`。

| 位置                | 內容                                                                                        |
| ------------------- | ------------------------------------------------------------------------------------------- |
| `stage.svelte.ts`   | 舞台狀態：跟隨房間、選引擎、載歌、分數、練習、歌詞位移、麥克風設定                          |
| `engine/`           | `StageEngine` 介面（`types.ts`）與瀏覽器、原生兩種實作；時鐘、解碼、收音、效果、評分 Worker |
| `engine/wasm/`      | `crates/kara-wasm` 產生，不要手改                                                           |
| `chart/`、`render/` | 歌譜整理與時間換算；歌詞與音高的 canvas                                                     |
| `ui/`               | 各階段畫面、播放器、面板、版面編輯                                                          |
| `parts.ts`          | 對唱分配                                                                                    |
| `demo/`             | 示範歌曲與模擬房間（只在 mock 模式載入）                                                    |

## 誰播放聲音

- 伺服器有原生音訊時用 `NativeEngine`：送指令，畫面跟著伺服器事件。
- 否則由舞台裝置用 `BrowserEngine` 播放、收音、評分，再把位置、音高與結果送給伺服器。
- 本機房間只有一個舞台播放聲音（`room.host`）。其他舞台只顯示歌詞，可以在麥克風面板用 `make_main_stage` 接手。斷線重連時由原本的舞台先送出 `position`，不跳回舊位置。
- 其他裝置只看畫面（viewer），或在線上房間各自播放並跟隨房主的時鐘。

## BrowserEngine 給其他模組的介面

| 方法                                         | 用途                                                                   |
| -------------------------------------------- | ---------------------------------------------------------------------- |
| `on('pitch', …)`、`on('live', …)`            | 音高與即時分數。`local` 為真表示本機產生，需要送出去                   |
| `pushPitch(part, frames)`、`pushLive(score)` | 遠端歌手的音高與分數送進畫面                                           |
| `audio()`                                    | `{ context, destination }`，遠端歌聲接到這裡，音量跟著混音的麥克風     |
| `micStream(index)`                           | 已加效果的本機麥克風，給 WebRTC。與本機監聽方式無關，一律含原聲        |
| `addMicStream(index, stream, latencyMs)`     | 外部串流當作一支麥克風評分，回傳移除函式。手機麥克風的 index 從 8 開始 |
| `setPlaybackDelay(ms)`                       | 接唱模式的播放延後，單位是實際毫秒，不隨變速改變                       |
| `follow(clock)`                              | 跟隨外部時鐘；小誤差微調速度，大誤差才跳。`null` 為自己當時鐘          |
| `setMicFx(index, fx)`、`setOffset(ms)`       | 即時改效果、歌詞位移，不中斷評分                                       |

`Singer.part` 是顏色與網路上的識別，`scorePart` 是實際要唱的句子（`'all'` 為整首）。多人唱同一份歌譜時兩者不同，由 `parts.ts` 決定。

## 恢復

- 播放中下載失敗：暫停並顯示「重試」，從原來的位置接著播。音訊處理程式停止時重建引擎。
- 評分 Worker 停止或沒有回應：這首歌沒有成績，但一定會進到下一首（`FINISH_MS`）。
- 更換麥克風、移動歌詞不會清掉已有的分數；改變難度、評分開關、共用麥克風才重新計分。

## 主機改了設定

- `session.info` 由 `session.reload()` 更新（收到 `info_changed` 或重新連線後），頁面不用重新整理。
- 要不要評分在歌曲開始時決定（`judged`），重試時沿用；開始前改的立即生效。
- 麥克風開關（`micAllowed`）在兩首歌之間套用，演唱中不動。錄音關閉則立即停止，已錄下的不上傳。

## 時間

- 位置一律是「現在聽到的」歌曲毫秒，由音訊執行緒的 `Mark` 換算，不要自己用計時器累加。
- `chart.offset_ms` 在 `prepare()` 套用到句、字、音符與拍點，之後的程式只看到位移後的時間。`sections` 與 `preview_ms` 不受位移影響。
- `Scorer` 會自己加 `offset_ms`，所以交給它的是位移後、`offset_ms` 為 0 的歌譜。

## 麥克風效果

原聲分成兩路：`kara-mic` 送往評分 Worker，`kara-fx`（kara-dsp 的 `VoiceChain`）處理聽到的聲音。評分永遠用原聲。瀏覽器不支援 WebAssembly SIMD 或模組載入失敗時改用 WebAudio 節點，只剩殘響、回音、等化與壓縮，也沒有防嘯叫；`engine.fx` 列出目前可用的效果。手機麥克風的聲音由 rtc 播放，不經過這裡的效果。

防嘯叫由 `guardOn()` 決定：房間的 `feedback.setting` 優先，其次是這台裝置的 `feedbackGuard`；都沒有指定時，監聽方式為 software 就開啟。瀏覽器無法得知輸出是不是耳機。送往線上房間的聲音不處理。偵測到時 `MicState.feedback` 為 true，舞台顯示一次提示。

伺服器設定的麥克風使用主機的裝置代碼，瀏覽器通常不認得。`matchDevice()` 先比對名稱，第一支再退回預設輸入。

## 歌詞與簡易模式

- 逐行歌詞（整句一個 token）整行亮起；沒有時間的歌詞（全部為 0）是可捲動的靜態畫面。
- `Song.mode = 'simple'` 或 `QueueItem.scoring = false`：沒有音高、分數與結果頁，只顯示下一首。簡易模式另外停用需要分離音軌的功能。

## 版面

`StagePrefs.items` 的 id：`song`、`singers`、`lane`、`lyrics`、`next`、`code`、`progress`。直向畫面加 `p:`，捲動與跟著音高的版面加 `scroll:`、`on_pitch:`，各自獨立儲存。沒有存的項目用預設值。`clean_video`（外觀的「自動隱藏歌名」）開啟時歌名在開始 9 秒後淡出。`subtitles`（外觀的「影片字幕」，只在有影片時出現）：`keep` 不處理，`dim` 從歌詞上緣壓暗到畫面底部，`raise` 讓歌詞結束在畫面高度 79% 的位置；已自訂的版面不受 `raise` 影響。第一次播放歌曲自己的影片時，控制列會問一次影片裡有沒有字幕（`localStorage` 的 `kara_subtitles_asked`）。

## 輪播背景

歌曲沒有影片與封面（或載不出來）時，輪播房主準備的圖片與影片。規則在 `render/rotation.ts`（純函式，有測試），畫面在 `ui/Rotator.svelte`，資料在 `backgrounds.svelte.ts`，只有舞台會載入。

- 進度放在 `Backdrop`，換歌、改設定或打開外觀面板都接著播。
- 最多兩個圖片或影片元素：目前的，加上正在淡出的或預先載入的下一個。離開時移除來源並釋放。
- 準備與成績畫面使用模糊的靜態畫面，影片取第一秒。太亮的畫面依下半部的平均亮度另外壓暗（`glare`）。
- 效果等級 1 起不淡入，等級 2 起影片只顯示靜態畫面。
- 主機關閉影片（`features.video`）時只輪播圖片（`playable`）；只有影片時當成清單是空的。
- `bind:playing` 只代表歌曲自己的影片，輪播的影片不影響字幕處理。

## 畫面效能

- 影片上的壓暗全部合成一張漸層（`ui/shade.ts`），包含音高區與字幕區。不要在影片上另外疊全螢幕圖層或 `filter`，內顯每多一層都要付一次全螢幕的成本。
- 封面只模糊一次，畫進 128 格寬的 canvas（`ui/Blur.svelte`）。影片顯示時封面不繪製。
- `render/quality.ts` 的 `Governor`：演唱中連續 4 秒低於目標（60 fps，螢幕較慢時依螢幕）就降一級，依序是關閉玻璃模糊、canvas 72%、canvas 50%。降級沒有幫助時還原。`window.__stage.level()` 回報目前等級。

## 按鍵

空白鍵播放暫停，左右跳轉，`R` 重唱，`N` 切歌，`M` 混音，`K` 調與速度面板，`V` 原唱，`A` A–B 重複，`L` 版面，`P` 音高樣式，`-`／`=` 變調，`[`／`]` 上一段或下一段，`,`／`.` 歌詞提早或延後 0.1 秒，`F` 全螢幕。遙控器與手把用方向鍵與確認鍵操作：控制列隱藏時左右鍵跳轉、上下鍵叫出控制列；焦點在控制列時方向鍵只移動焦點。

控制列的清單圖示打開 `ui/Songs.svelte`：演唱中選下一首歌、調整待唱清單，不離開舞台。演唱中離開舞台會先詢問。

## 示範

`pnpm dev --mode mock` 後開 `/stage`，網址參數：`phase=idle|ready|singing|result`、`t=秒`、`hold`（不自動換階段）、`solo`、`four`、`eight`、`long`、`empty`、`nochart`、`broken`、`simple`、`plain`、`unscored`、`noart`（沒有封面與影片）、`badart`（封面與影片載不出來）、`nobg`（輪播清單是空的）、`bgbroken`（清單裡有壞檔）、`mic`（用真的麥克風，不用模擬歌手）。`window.__stage.perf()` 回報每格花費的 JavaScript 時間。
