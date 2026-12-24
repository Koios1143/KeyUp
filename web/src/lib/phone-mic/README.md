# phone-mic

手機當麥克風，主機使用原生音訊時走這裡：未壓縮的聲音直接送到主機，再進 `kara-audio` 的 `ExternalMic`。瀏覽器播放的舞台與線上房間走 `lib/rtc`（WebRTC）。

- `openPhoneMic({ stream, client, onstate })` 開始傳送，回傳的 `close()` 結束。不會停止傳入的音軌；`track.enabled = false` 會送出靜音。
- 聲音從音訊執行緒直接到背景執行緒（`tap.worklet.ts` → `mic.worker.ts`），介面忙碌時不會中斷。
- 斷線會自動重連，分數延續。被拒絕時 `phase` 是 `closed`，原因在 `error`。
- `latencyMs` 從手機收音算到主機混音器。瀏覽器不一定回報真正的收音延遲，未回報時以 10 ms 計，所以實際可能更長。
- 塞住超過 150 ms 就丟掉聲音，由主機補上，不讓延遲累積。
- 手機端不做回授抑制。打開「從喇叭播放」時由主機的防嘯叫處理；手機離喇叭太近、音量太大時仍可能嘯叫。

封包格式與規則見 `docs/CONTRACTS.md`。測試：`npx vitest run src/lib/phone-mic`。
