# kara-wasm

`kara-dsp` 的瀏覽器介面。主執行緒、Worker、AudioWorklet 都能用，不需要 SharedArrayBuffer。

## 建置

```
scripts/build-wasm.ps1      # Windows
scripts/build-wasm.sh       # macOS / Linux / Git Bash
```

輸出到 `web/src/stage/engine/wasm/`：`kara.js`、`kara_bg.wasm`、`kara.d.ts`、`text-codec.js`。腳本會安裝 `wasm32-unknown-unknown` 目標，並把版本相符的 `wasm-bindgen` 工具放在 `.cache/tools`，最後執行 node 測試。產生的檔案不要手改。

## 在 AudioWorklet 使用

AudioWorklet 不能 fetch，多數瀏覽器也沒有 `TextDecoder`。因此由主執行緒編譯好模組再傳進去；缺少的 `TextEncoder`／`TextDecoder` 由 `text-codec.js` 補上（`kara.js` 已自動匯入）。

```js
// 主執行緒
import wasmUrl from './wasm/kara_bg.wasm?url';
import workletUrl from './worklet.js?worker&url';

const wasm = await WebAssembly.compileStreaming(fetch(wasmUrl));
await ctx.audioWorklet.addModule(workletUrl);
const node = new AudioWorkletNode(ctx, 'kara-pitch', { numberOfOutputs: 0 });
node.port.postMessage({ wasm, chart: JSON.stringify(chart), f0: JSON.stringify(f0) });
```

```js
// worklet.js
import { initSync, PitchDetector, Scorer } from './wasm/kara.js';

const SILENCE = new Float32Array(128);
registerProcessor('kara-pitch', class extends AudioWorkletProcessor {
  constructor() {
    super();
    this.port.onmessage = ({ data }) => {
      if (data.wasm) {
        initSync({ module: data.wasm });
        this.detector = new PitchDetector(sampleRate);
        this.scorer = new Scorer(data.chart, 'a', 0, 'normal', data.f0);
      }
      if (data.origin !== undefined) this.origin = data.origin; // 第 0 個取樣對應的歌曲時間（已扣延遲）
    };
  }
  process([input]) {
    if (!this.detector) return true;
    const n = this.detector.push(input[0] ?? SILENCE); // 沒有輸入時也要送，時間才會前進
    for (let i = 0; i < n; i++) {
      const live = this.scorer.push(this.origin + this.detector.tMs(i), this.detector.midi(i), this.detector.confidence(i), this.detector.rmsDb(i));
      this.port.postMessage({ midi: this.detector.midi(i), live });
    }
    return true;
  }
});
```

- 若某個瀏覽器無法傳送 `WebAssembly.Module`，改傳 `ArrayBuffer`，`initSync({ module: buffer })` 一樣可用。
- 主執行緒可用預設匯出：`import init from './wasm/kara.js'; await init();`
- 每個執行環境只需初始化一次。物件不用時呼叫 `free()`；`scorer.finish()` 會自動釋放。
- 沒有音高時 `midi` 是 `NaN`，也要送進 `scorer.push`。
- 結構化資料都是 kara-core 型別的 JSON 字串；格式錯誤會丟出 `Error`。
- `BleedCanceller`：`process(mic, left, right)` 就地處理，之後再 `detector.push(mic)`、`canceller.filter(detector)`；音高時間要扣掉 `latencyMs()`。

## 人聲效果

`VoiceChain` 是單聲道輸入、立體聲輸出，每支麥克風一個。評分用的 `PitchDetector` 要接輸入，不要接效果後的聲音。

```js
// fx-worklet.js
import { initSync, VoiceChain } from './wasm/kara.js';

registerProcessor('kara-fx', class extends AudioWorkletProcessor {
  constructor({ processorOptions: { wasm, fx, chart, key, bpm } }) {
    super();
    initSync({ module: wasm });
    this.chain = new VoiceChain(sampleRate);
    this.chain.setFx(JSON.stringify(fx));
    this.chain.setSong(JSON.stringify(chart), key, bpm); // 三者都可以是 undefined
    this.port.onmessage = ({ data }) => {
      if (data.fx) this.chain.setFx(JSON.stringify(data.fx)); // 可跟著滑桿即時呼叫
      if (data.key !== undefined) this.chain.setKey(data.key);
      if (data.position !== undefined) this.chain.setPosition(data.position ?? NaN, data.rate);
      if (data.wetOnly !== undefined) this.chain.setWetOnly(data.wetOnly);
      if (data.guard !== undefined) this.chain.setFeedbackGuard(data.guard); // 防嘯叫；狀態在 feedbackActive、feedbackHz
    };
  }
  process([input], [output]) {
    if (input[0]) this.chain.process(input[0], output[0], output[1]);
    else this.chain.process(new Float32Array(128), output[0], output[1]); // 讓回音與殘響自然結束
    return true;
  }
});
```

```js
// 主執行緒
const { fx } = singer; // 或 JSON.parse(fxPreset('karaoke'))
const node = new AudioWorkletNode(ctx, 'kara-fx', { outputChannelCount: [2], processorOptions: { wasm, fx, chart, key: song.musical_key, bpm: song.bpm } });
```

- `setPosition(ms, rate)` 的 `ms` 是歌手唱出下一個輸入取樣時聽到的歌曲時間，也就是播放位置減去來回延遲 × 速度。之後會自行前進，只有播放、暫停、跳轉、變速時需要再送。
- `latencyMs()`：一般是 0；修音或變聲開啟時人聲晚 20 ms。
- 歌手直接從錄音介面聽到自己時用 `setWetOnly(true)`，只輸出回音、殘響與和聲，修音與變聲不會作用。

## 測試

`node crates/kara-wasm/tests/smoke.mjs`：移除 `fetch` 與文字編碼物件，以預先編譯的模組和 128 取樣區塊跑完整流程。

## 已知限制

- 已在 Chromium 的 AudioWorklet（OfflineAudioContext）驗證載入與偵測；Firefox、Safari 與實際麥克風尚未測。
- 使用 WebAssembly SIMD，需要 Chrome 91、Firefox 89、Safari 16.4 以上。
