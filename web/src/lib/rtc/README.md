# rtc：線上合唱、通話、手機麥克風

瀏覽器之間直接傳聲音（WebRTC mesh，最多 6 人）。伺服器只轉送 `signal`，不經手聲音。

## 介面

`import { rtc, stageKind, isOnline } from '@/lib/rtc'`，全站一個 `rtc`，換頁不中斷。

| 用途               | 呼叫                                                                                                                               |
| ------------------ | ---------------------------------------------------------------------------------------------------------------------------------- |
| 舞台開啟           | `const close = rtc.openStage(engine)`；`engine` 符合 `EngineHook`（`setPlaybackDelay`、`position`、`audio`、`micStream` 皆可省略） |
| 加入、離開通話     | `rtc.joinCall()` 再 `rtc.micOn()`；`rtc.leaveCall()`                                                                               |
| 手機當麥克風       | `rtc.startPhoneMic()`、`stopPhoneMic()`；舞台從 `rtc.phoneMics` 取得 `stream` 與 `latencyMs()`                                     |
| 音高、即時分數     | `rtc.sendPitch`、`sendLive`；接收用 `onPitch`、`onLive`。發送者是成員 id；主機內建音訊送出的為 `null`                              |
| 分部模式目前輪到誰 | `rtc.setActivePart(part)`                                                                                                          |
| 畫面               | `<CallStrip />`：成員、延遲、靜音鍵，可直接放在舞台上；`names` 顯示名稱並省略靜音鍵                                                |
| 反應圖示           | `REACTIONS`、`isReaction`（`reactions.ts`）                                                                                        |

舞台連線的身分用 `stageKind()`：線上房間為 `singer`，本機房間為 `stage`。

## 對齊方式（`delays.ts`，純函式）

歌手跟著自己聽到的伴奏唱；聽眾的伴奏延後到最慢的歌聲抵達，較早到的歌聲補上差額。

- 一起唱（預設）：唱的人之間不連線，也都不延後；只有旁觀的人聽得到，伴奏延後到最慢的歌聲。每位歌手最多送給 6 位旁觀者（`MAX_LISTENERS`），只在播放時送。每個人的 Key 不同時，歌聲先移到旁觀者聽到的 Key（`stage/watch.ts`、`rtc.setShifts`，多 20 毫秒）；`rtc.hear` 選擇要聽誰。
- 輪流：歌手不延後，其他人延後。
- 分部：歌手都不延後，聽到彼此會稍晚（畫面顯示幾毫秒）。
- 合唱：第 n 位聽得到前面所有人，伴奏依序延後；前面的人聽不到後面。

延遲 = RTT/2 + 抖動緩衝 + 收音 + 輸出 + `PIPELINE_MS`。`PIPELINE_MS` 依 loopback 測試校正。延後的時間變大立即套用，變小要穩定 8 秒。

## 連線

- 本機房間不使用任何外部伺服器。線上房間依序使用：加入房間時伺服器給的清單（含 TURN 帳號密碼）、`/info` 的清單、這台裝置在房間頁填的設定；都沒有時只用 `stun:stun.cloudflare.com:3478`（`ice.ts`）。擁有者在「設定 › 網路與手機」統一設定。
- 主持人靜音走 `set_member { member_id, mic: false }`，由伺服器執行：收到後關掉自己的麥克風，重新整理也維持靜音，本人可以自行取消。請人開麥克風只是提示。
- 被請離（4403）或房間關閉（4410）時停止傳送聲音，不自動重連（`rtc.end()`）。
- 主機用內建音訊時，本機房間的手機麥克風走 `Link.direct`（`lib/phone-mic`），直接送到主機，不建立瀏覽器之間的連線。
- 手機麥克風在本機房間只送給 `stage`，在線上房間只送給同一帳號的畫面。沒有舞台時不能開啟；使用中舞台關閉時，連線中斷再過 5 秒仍沒有舞台就關閉麥克風並提示（實測從關閉舞台起約 12–14 秒，這段時間沒有人收得到）。舞台只接收手機的聲音，不會把自己的麥克風送給手機（`topology.ts` 的 `mayHear`）。
- 線上房間由舞台用手機收音評分，並把同一段聲音轉送給其他人（`Rtc.relay`）；手機斷線後改回舞台自己的麥克風。
- `SingerSlot.member_id` 是點歌的裝置，不一定能演唱。線上房間一律用 `performerFor()` 找同一帳號開著的舞台，不要直接比對 `member_id`。
- 主機的「麥克風」開關只影響本機房間；線上房間的人用自己的裝置收音（`session.microphone`）。
- 已被移出房間的人會立刻中斷連線，即使點對點還連著。
- 靜音狀態跟著分頁保留。麥克風沒開時會告訴伺服器，合唱才不會等一個沒有聲音的人。
- 斷線會先重啟 ICE，再重建連線。

## 測試

- `pnpm vitest run src/lib/rtc`
- `node src/lib/rtc/testing/run.mjs [chain,turns,split,phone,private,recover,six]`（在 `web/` 執行，用系統的 Edge 或 Chrome 與假麥克風；埠號用 `RTC_TEST_PORT` 指定）

## 已知限制

- 上傳量：每位歌手對每位旁觀者約 165 kbps（2026-12-27 量測，8 人同時唱、1 人旁觀，旁觀者下載約 1.3 Mbps）。
- 只在同一台電腦的多個分頁量測過。真實網路、藍牙耳機、iOS Safari、TURN 尚未驗證。
- 手機直接送到主機時，顯示的延遲只含瀏覽器回報的收音延遲（至少算 10 ms），真手機的實際值可能更高。
- 主持人靜音由伺服器記錄、由對方的瀏覽器關閉麥克風；瀏覽器之間直接傳聲音，伺服器攔不到。不理會的人請用「離開房間」。
