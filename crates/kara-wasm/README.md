# kara-wasm

The browser interface of `kara-dsp`. Works on the main thread, in a Worker and in an AudioWorklet, and does not need SharedArrayBuffer.

## Building

```
scripts/build-wasm.ps1      # Windows
scripts/build-wasm.sh       # macOS / Linux / Git Bash
```

The output goes to `web/src/stage/engine/wasm/`: `kara.js`, `kara_bg.wasm`, `kara.d.ts`, `kara_bg.wasm.d.ts`, `text-codec.js`. The scripts install the `wasm32-unknown-unknown` target, put the matching version of the `wasm-bindgen` tool in `.cache/tools`, and finally run the node test. Do not edit the generated files by hand.

## Use in an AudioWorklet

An AudioWorklet cannot fetch, and most browsers have no `TextDecoder` there either. So the main thread compiles the module and passes it in; the missing `TextEncoder` / `TextDecoder` are provided by `text-codec.js` (already imported by `kara.js`).

```js
// main thread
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
      if (data.origin !== undefined) this.origin = data.origin; // song time of sample 0 (latency already subtracted)
    };
  }
  process([input]) {
    if (!this.detector) return true;
    const n = this.detector.push(input[0] ?? SILENCE); // push even without input, so that time advances
    for (let i = 0; i < n; i++) {
      const live = this.scorer.push(this.origin + this.detector.tMs(i), this.detector.midi(i), this.detector.confidence(i), this.detector.rmsDb(i));
      this.port.postMessage({ midi: this.detector.midi(i), live });
    }
    return true;
  }
});
```

- If a browser cannot transfer a `WebAssembly.Module`, pass an `ArrayBuffer` instead; `initSync({ module: buffer })` works the same.
- The main thread can use the default export: `import init from './wasm/kara.js'; await init();`
- Each execution context only needs to initialize once. Call `free()` on objects that are no longer used; `scorer.finish()` releases it automatically.
- Without a pitch, `midi` is `NaN`, which must be passed to `scorer.push` too.
- All structured data is JSON strings of kara-core types; a bad format throws an `Error`.
- `BleedCanceller`: `process(mic, left, right)` works in place, followed by `detector.push(mic)` and `canceller.filter(detector)`; subtract `latencyMs()` from pitch times.

## Vocal effects

`VoiceChain` takes mono input and gives stereo output, one per microphone. The `PitchDetector` used for scoring must be fed from the input, not from the sound after effects.

```js
// fx-worklet.js
import { initSync, VoiceChain } from './wasm/kara.js';

registerProcessor('kara-fx', class extends AudioWorkletProcessor {
  constructor({ processorOptions: { wasm, fx, chart, key, bpm } }) {
    super();
    initSync({ module: wasm });
    this.chain = new VoiceChain(sampleRate);
    this.chain.setFx(JSON.stringify(fx));
    this.chain.setSong(JSON.stringify(chart), key, bpm); // all three may be undefined
    this.port.onmessage = ({ data }) => {
      if (data.fx) this.chain.setFx(JSON.stringify(data.fx)); // can follow a slider live
      if (data.key !== undefined) this.chain.setKey(data.key);
      if (data.position !== undefined) this.chain.setPosition(data.position ?? NaN, data.rate);
      if (data.wetOnly !== undefined) this.chain.setWetOnly(data.wetOnly);
      if (data.guard !== undefined) this.chain.setFeedbackGuard(data.guard); // feedback protection; state in feedbackActive, feedbackHz
    };
  }
  process([input], [output]) {
    if (input[0]) this.chain.process(input[0], output[0], output[1]);
    else this.chain.process(new Float32Array(128), output[0], output[1]); // let echo and reverb end naturally
    return true;
  }
});
```

```js
// main thread
const { fx } = singer; // or JSON.parse(fxPreset('karaoke'))
const node = new AudioWorkletNode(ctx, 'kara-fx', { outputChannelCount: [2], processorOptions: { wasm, fx, chart, key: song.musical_key, bpm: song.bpm } });
```

- The `ms` in `setPosition(ms, rate)` is the song time the singer hears when singing the next input sample, that is, the playback position minus round-trip latency × speed. It advances by itself from there, and only needs to be sent again on play, pause, seek and speed change.
- `latencyMs()`: normally 0; the voice is 20 ms late with tune or voice change on.
- Use `setWetOnly(true)` when singers hear themselves directly through the audio interface: only echo, reverb and harmony are output, and tune and voice change have no effect.

## Tests

`node crates/kara-wasm/tests/smoke.mjs`: removes `fetch` and the text encoding objects, and runs the whole flow with a precompiled module and 128-sample blocks.

## Known limitations

- Loading and detection have been verified in a Chromium AudioWorklet (OfflineAudioContext); Firefox, Safari and real microphones have not been tested yet.
- Uses WebAssembly SIMD, which needs Chrome 91, Firefox 89, Safari 16.4 or later.
